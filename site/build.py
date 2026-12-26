"""Build the bilingual project site and user guides from the latest stable release."""

import json
import re
import shutil
import sys
from html import escape
from pathlib import Path
from string import Template
from xml.etree import ElementTree as ET

import markdown
from markdown.extensions.toc import slugify_unicode

SITE = Path(__file__).resolve().parent
ROOT = SITE.parent
OUT = ROOT / 'target/pages/GNSScope'
REPO = 'https://github.com/Sereinme/GNSScope'
HOME = 'https://sereinme.github.io/GNSScope/'
PROXY = 'https://gh-proxy.com/'
VIEWS = ('overview', 'iq', 'acquisition', 'tracking', 'navigation', 'observations', 'position', 'compare')


def release_links(release):
    tag = release['tag_name']
    if release['draft'] or release['prerelease'] or not re.fullmatch(r'v\d+\.\d+\.\d+', tag):
        raise ValueError('Expected a stable release')
    files = {
        'apple': 'macos-arm64.dmg', 'intel': 'macos-x86_64.dmg',
        'setup': 'windows-x86_64-setup.exe', 'zip': 'windows-x86_64-portable.zip',
        'deb': 'linux-x86_64.deb', 'tar': 'linux-x86_64.tar.gz',
    }
    names = {key: f'GNSScope-{tag}-{suffix}' for key, suffix in files.items()}
    names['sums'] = 'SHA256SUMS'
    public = {a['name']: a for a in release['assets'] if a['state'] == 'uploaded' and a['size'] > 0}
    links = {}
    digests = []
    for key, name in names.items():
        url = f'{REPO}/releases/download/{tag}/{name}'
        if name not in public or public[name]['browser_download_url'] != url:
            raise ValueError(f'Missing or unexpected release asset: {name}')
        links[key] = url
        if key != 'sums':
            digest = public[name].get('digest') or ''
            if not re.fullmatch(r'sha256:[0-9a-f]{64}', digest):
                raise ValueError(f'Missing SHA-256 for {name}')
            digests.append(f'<dt>{name}</dt><dd>{digest[7:]}</dd>')
    return dict(links, proxy=PROXY, digests=''.join(digests), tag=tag, release=f'{REPO}/releases/tag/{tag}')


def guide_link(url, base, links):
    if url == f'{REPO}/releases/latest':
        return '../#downloads'
    if url.startswith(f'{REPO}/releases/download/') and url in links.values():
        return PROXY + url
    if url.startswith(('#', 'https://')):
        return url
    if re.fullmatch(r'docs/screenshots/[\w/-]+\.(png|gif|webp)', url):
        dest = OUT / url
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / url, dest)
        return base + url
    kind = 'tree' if url.partition('#')[0].endswith('/') else 'blob'
    return f'{REPO}/{kind}/main/{url}'


def examples(table, title):
    """Present the guide's two-column screenshot table as responsive figures."""
    details = ET.Element('details')
    ET.SubElement(details, 'summary').text = title
    gallery = ET.SubElement(details, 'div', {'class': 'gallery'})
    rows = table.findall('.//tr')
    for start in range(0, len(rows), 3):
        labels, images, captions = rows[start:start + 3]
        for label, cell, caption in zip(labels, images, captions, strict=True):
            figure = ET.SubElement(gallery, 'figure')
            figure.append(label.find('.//a'))
            shot = cell.find('img')
            ET.SubElement(figure, 'a', href=shot.attrib['src']).append(shot)
            caption.tag = 'figcaption'
            figure.append(caption)
    return details


def manual(source, base, links, text):
    # Use the checked-in guide as the only source of instructions and figures.
    md = (ROOT / source).read_text(encoding='utf-8').replace('<details>', '<details markdown="1">')
    html = markdown.markdown(md, extensions=['tables', 'fenced_code', 'md_in_html', 'toc'],
                             extension_configs={'toc': {'slugify': slugify_unicode}})
    doc = ET.fromstring(f'<div class="prose">{html}</div>')
    # The website supplies the title, home link, language switch and chapter navigation.
    doc.remove(doc.find('h1'))
    home = doc.find('p/a')
    if home is not None and home.get('href') in ('README.md', 'README.zh-CN.md'):
        doc.remove(doc.find('p'))
    contents = []
    for el in doc:
        if el.tag in ('h2', 'h3'):
            title = escape(''.join(el.itertext()))
            contents.append(f'<a class="level-{el.tag}" href="#{el.attrib["id"]}">{title}</a>')
    for anchor in doc.iter('a'):
        url = anchor.attrib['href']
        # The manual's verification example follows the package offered on this site.
        if url.startswith(f'{REPO}/releases/download/') and url.endswith('/SHA256SUMS'):
            anchor.text = f"{links['tag']} SHA256SUMS · gh-proxy"
            url = links['sums']
        anchor.set('href', guide_link(url, base, links))
    for image in doc.iter('img'):
        image.set('src', guide_link(image.attrib['src'], base, links))
        image.set('loading', 'lazy')
    # Walk backwards so grouping a gallery with its source note keeps indices stable.
    for index in reversed(range(len(doc))):
        el = doc[index]
        if el.tag == 'table' and el.find('.//img') is not None:
            doc[index] = examples(el, text['examples'])
            note = doc[index + 1] if index + 1 < len(doc) else None
            if note is not None and any(a.get('href', '').endswith('/MANIFEST.md') for a in note.iter('a')):
                doc[index].append(note)
                doc.remove(note)
        elif el.tag in ('pre', 'table'):
            wrapper = ET.Element('div', {'class': 'scroll', 'tabindex': '0'})
            wrapper.append(el)
            doc[index] = wrapper
    return dict(chapters='\n'.join(contents), article=ET.tostring(doc, encoding='unicode', method='html'),
                original=f'{REPO}/blob/main/{source}')


def template(name, values):
    return Template((SITE / name).read_text(encoding='utf-8')).substitute(values)


def render(lang, links):
    zh = lang == 'zh'
    text = json.loads((SITE / f'{lang}.json').read_text(encoding='utf-8'))
    prefix = '../' if zh else './'
    folder = OUT / 'zh' if zh else OUT
    folder.mkdir(exist_ok=True, parents=True)
    views = text.pop('views')
    if list(views) != list(VIEWS):
        raise ValueError(f'Expected the eight workbench views in order for {lang}')
    tabs = []
    for view, (name, caption) in views.items():
        image = f'{view}-{lang}.webp'
        shutil.copyfile(SITE / 'assets' / image, OUT / 'assets' / image)
        tabs.append(f'<a href="{prefix}assets/{image}" data-caption="{escape(caption)}">{escape(name)}</a>')
    context = dict(
        **{key: escape(value) for key, value in text.items()}, **links,
        repo=REPO, home=HOME, base=prefix, lang=lang, locale='zh-CN' if zh else 'en',
        alternate='../' if zh else 'zh/', canonical=HOME + ('zh/' if zh else ''),
        guide='guide/', front='', active='', path='', extraStyle='', script='preview',
        tabs='\n                '.join(tabs), first=escape(views['overview'][0]),
        caption=escape(views['overview'][1]),
    )
    context['content'] = template('index.html', context)
    page = template('layout.html', context)
    expected = [PROXY + url for url in links.values() if url.startswith(f'{REPO}/releases/download/')]
    actual = [url for url in re.findall(r'href="([^"]+)"', page) if url.startswith(PROXY)]
    if len(actual) != 7 or sorted(actual) != sorted(expected):
        raise ValueError('Expected six proxied packages and SHA256SUMS')
    (folder / 'index.html').write_text(page, encoding='utf-8')

    base = '../../' if zh else '../'
    source = 'GUIDE.zh-CN.md' if zh else 'GUIDE.md'
    context.update(manual(source, base, links, text), base=base, front='../', guide='#top',
                   active=' aria-current="page"', path='guide/', script='guide',
                   extraStyle=f'<link rel="stylesheet" href="{base}guide.css">',
                   title=context['guideTitle'], description=context['guideDescription'],
                   canonical=context['canonical'] + 'guide/',
                   alternate=base + ('guide/' if zh else 'zh/guide/'))
    context['content'] = template('guide.html', context)
    (folder / 'guide').mkdir(exist_ok=True)
    (folder / 'guide/index.html').write_text(template('layout.html', context), encoding='utf-8')


def check_links():
    pages = {file: file.read_text(encoding='utf-8') for file in OUT.rglob('index.html')}
    for file, page in pages.items():
        for url in re.findall(r'(?:src|href)="([^"]+)"', page):
            if url.startswith('https://'):
                continue
            path, _, anchor = url.partition('#')
            target = (file.parent / path).resolve() if path else file
            if target.is_dir():
                target /= 'index.html'
            if not target.is_relative_to(OUT) or not target.is_file():
                raise ValueError(f'{file}: missing website asset {url}')
            if anchor and target in pages and f'id="{anchor}"' not in pages[target]:
                raise ValueError(f'{file}: unknown section {url}')


def main():
    links = release_links(json.loads(Path(sys.argv[1]).read_text(encoding='utf-8')))
    assets = OUT / 'assets'
    assets.mkdir(parents=True, exist_ok=True)
    for name in ('GNSScope.svg', 'about-night.png'):
        shutil.copyfile(ROOT / 'crates/gnsscope/assets' / name, assets / name)
    for name in ('brands.svg', 'inter-latin.woff2', 'inter-LICENSE.txt'):
        shutil.copyfile(SITE / 'assets' / name, assets / name)
    for name in ('site.css', 'guide.css', 'menu.js', 'preview.js', 'guide.js'):
        shutil.copyfile(SITE / name, OUT / name)
    render('zh', links)
    render('en', links)
    check_links()
    print(f"Built English and Chinese home pages and user guides for {links['tag']} in {OUT}")


if __name__ == '__main__':
    main()
