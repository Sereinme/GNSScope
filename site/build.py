"""Build the bilingual site from stable GitHub releases and local Markdown."""

import json
import re
import shutil
import sys
from datetime import datetime, timezone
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
TAG = re.compile(r'v[0-9]+\.[0-9]+\.[0-9]+')


def release_links(release):
    tag = release['tag_name']
    if release['draft'] or release['prerelease'] or not TAG.fullmatch(tag):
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


def release_history(pages, latest):
    """Read gh --paginate --slurp output. GitHub's Latest designation is independent of date."""
    summaries = json.loads((SITE / 'changelog.json').read_text(encoding='utf-8'))
    releases = {}
    for page in pages:
        for release in page:
            tag = release['tag_name']
            if release['draft'] or release['prerelease'] or not TAG.fullmatch(tag):
                continue
            published = datetime.fromisoformat(release['published_at']).astimezone(timezone.utc)
            if tag in releases:
                raise ValueError(f'Duplicate release {tag}')
            if tag in summaries:
                summary = summaries[tag]
            else:
                # New releases open with plain English and Chinese lines (docs/releases/README.md).
                intro = (release['body'] or '').split('##', 1)[0]
                lines = [s.strip() for s in intro.splitlines() if s.strip() and not s.startswith('#')]
                chinese = re.compile(r'[\u4e00-\u9fff]')
                summary = {'en': ' '.join(s for s in lines if not chinese.search(s)),
                           'zh': ' '.join(s for s in lines if chinese.search(s))}
            if not all(summary[lang].strip() for lang in ('en', 'zh')):
                raise ValueError(f'Provide a bilingual opening or add {tag} to site/changelog.json')
            releases[tag] = (published, summary)
    if latest not in releases:
        raise ValueError(f'Current release {latest} missing from history')
    return sorted(releases.items(), key=lambda entry: entry[1][0], reverse=True)


def changelog(history, lang, latest, text):
    chapters = []
    entries = []
    for tag, (published, summary) in history:
        date = published.date().isoformat()
        badge = f'<span>{text["latest"]}</span>' if tag == latest else ''
        time = f'<time datetime="{date}">{date}</time>'
        chapters.append(f'<a class="version" href="#{tag}">{tag} {time}</a>')
        entries.append(f'<h2 id="{tag}"><a href="#{tag}">{tag}</a>{badge}{time}</h2>'
                       f'<p>{escape(summary[lang])}</p>'
                       f'<a class="notes" href="{REPO}/releases/tag/{tag}">{text["notes"]} · {tag}'
                       '<svg aria-hidden="true"><use href="#arrow"/></svg></a>')
    return dict(chapters='\n'.join(chapters), original=f'{REPO}/releases', icon='history',
                article=f'<div class="prose history"><p>{text["changelogDescription"]}</p>{"".join(entries)}</div>',
                search=text['searchVersions'], noResults=text['noVersions'], contents=text['versions'])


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


def manual(source, base, links, text, lang, reference=False):
    md = (ROOT / source).read_text(encoding='utf-8').replace('<details>', '<details markdown="1">')
    html = markdown.markdown(md, extensions=['tables', 'fenced_code', 'md_in_html', 'attr_list', 'toc'],
                             extension_configs={'toc': {'slugify': slugify_unicode}})
    doc = ET.fromstring(f'<div class="prose">{html}</div>')
    # The website supplies the title, home link, language switch and chapter navigation.
    doc.remove(doc.find('h1'))
    home = doc.find('p/a')
    if home is not None and home.get('href') in ('README.md', 'README.zh-CN.md'):
        doc.remove(doc.find('p'))
    if reference:
        doc.set('class', 'prose reference')
        if [h.get('id') for h in doc.findall('h3') if h.get('id') in VIEWS] != list(VIEWS):
            raise ValueError(f'Missing or out-of-order workbench views in {source}')
    contents = []
    for el in doc:
        if el.tag in ('h2', 'h3'):
            title = escape(''.join(el.itertext()))
            contents.append(f'<a class="level-{el.tag}" href="#{el.attrib["id"]}">{title}</a>')
    for anchor in doc.iter('a'):
        url = anchor.attrib['href']
        if reference and url.startswith(('../GUIDE.md', '../GUIDE.zh-CN.md')):
            # Keep previous /guide/#... bookmarks on the corresponding tutorial links.
            section = url.partition('#')[2]
            anchor.set('href', '../tutorial/' + (f'#{section}' if section else ''))
            if section:
                anchor.set('id', section)
            continue
        # The tutorial's verification example follows the package offered on this site.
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
        if reference and el.tag == 'h3' and el.get('id') in VIEWS:
            url = f'{base}assets/{el.get("id")}-{lang}.webp'
            ET.SubElement(el, 'a', {'class': 'screenshot', 'href': url,
                                    'aria-label': f'{el.text} · {text["screenshot"]}'}).text = text['screenshot']
        elif el.tag == 'table' and el.find('.//img') is not None:
            doc[index] = examples(el, text['examples'])
            note = doc[index + 1] if index + 1 < len(doc) else None
            if note is not None and any(a.get('href', '').endswith('/MANIFEST.md') for a in note.iter('a')):
                doc[index].append(note)
                doc.remove(note)
        elif reference and el.tag == 'table':
            # A named row can be linked directly from a search hit, even on small screens.
            for row in el.findall('tbody/tr'):
                key = slugify_unicode(''.join(row[0].itertext()), '-')
                row.set('id', f'param-{key}')
                row[1].set('data-label', el.find('thead/tr/th[2]').text)
        elif el.tag in ('pre', 'table'):
            wrapper = ET.Element('div', {'class': 'scroll', 'tabindex': '0'})
            wrapper.append(el)
            doc[index] = wrapper
    return dict(chapters='\n'.join(contents), article=ET.tostring(doc, encoding='unicode', method='html'),
                original=f'{REPO}/blob/main/{source}')


def template(name, values):
    return Template((SITE / name).read_text(encoding='utf-8')).substitute(values)


def render(lang, links, history):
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
        guide='guide/', changelog='changelog/', front='', guideActive='', changelogActive='',
        path='', extraStyle='', script='preview',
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

    def article(name, values):
        path = name + '/'
        data = dict(context, base=base, front='../', guide='../guide/', changelog='../changelog/',
                    path=path, script='guide', icon='book', pageLabel=context[name + 'Label'],
                    extraStyle=f'<link rel="stylesheet" href="{base}guide.css">',
                    title=context[name + 'Title'], description=context[name + 'Description'],
                    canonical=context['canonical'] + path, alternate=base + ('' if zh else 'zh/') + path)
        if name != 'tutorial':
            data[name] = '#top'
            data[name + 'Active'] = ' aria-current="page"'
        data.update(values)
        data['content'] = template('guide.html', data)
        (folder / path).mkdir(exist_ok=True)
        (folder / path / 'index.html').write_text(template('layout.html', data), encoding='utf-8')

    tutorial = 'GUIDE.zh-CN.md' if zh else 'GUIDE.md'
    article('tutorial', dict(manual(tutorial, base, links, text, lang), search=context['searchTutorial']))
    article('guide', manual(f'site/guide.{lang}.md', base, links, text, lang, reference=True))
    article('changelog', changelog(history, lang, links['tag'], context))


def check_links():
    pages = {file: file.read_text(encoding='utf-8') for file in OUT.rglob('index.html')}
    reference = re.compile(r'<h[23] id="([^"]+)"')
    if reference.findall(pages[OUT / 'guide/index.html']) != reference.findall(pages[OUT / 'zh/guide/index.html']):
        raise ValueError('Guide sections must align across languages')
    for file, page in pages.items():
        ids = re.findall(r' id="([^"]+)"', page)
        if len(ids) != len(set(ids)):
            raise ValueError(f'{file}: duplicate ids {set(i for i in ids if ids.count(i) > 1)}')
        if file.parent.name == 'guide':
            tutorial = pages[file.parent.parent / 'tutorial/index.html']
            for key in reference.findall(tutorial):
                if key not in ids:
                    raise ValueError(f'{file}: missing previous guide section #{key}')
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
    history = release_history(json.loads(Path(sys.argv[2]).read_text(encoding='utf-8')), links['tag'])
    assets = OUT / 'assets'
    assets.mkdir(parents=True, exist_ok=True)
    for name in ('GNSScope.svg', 'about-night.png'):
        shutil.copyfile(ROOT / 'crates/gnsscope/assets' / name, assets / name)
    for name in ('brands.svg', 'inter-latin.woff2', 'inter-LICENSE.txt'):
        shutil.copyfile(SITE / 'assets' / name, assets / name)
    for name in ('site.css', 'guide.css', 'menu.js', 'preview.js', 'guide.js'):
        shutil.copyfile(SITE / name, OUT / name)
    render('zh', links, history)
    render('en', links, history)
    check_links()
    print(f"Built both languages for {links['tag']} with {len(history)} releases in {OUT}")


if __name__ == '__main__':
    main()
