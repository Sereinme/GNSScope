"""Build both GitHub Pages entry points using a public GitHub release response."""

import json
import re
import shutil
import sys
from html import escape
from pathlib import Path
from string import Template

SITE = Path(__file__).resolve().parent
ROOT = SITE.parent
OUT = ROOT / 'target/pages/GNSScope'
REPO = 'https://github.com/Sereinme/GNSScope'
HOME = 'https://sereinme.github.io/GNSScope/'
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
    for key, name in names.items():
        url = f'{REPO}/releases/download/{tag}/{name}'
        if name not in public or public[name]['browser_download_url'] != url:
            raise ValueError(f'Missing or unexpected release asset: {name}')
        links[key] = url
    return dict(links, tag=tag, release=f'{REPO}/releases/tag/{tag}')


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
    page = Template((SITE / 'index.html').read_text(encoding='utf-8')).substitute(
        **{key: escape(value) for key, value in text.items()}, **links,
        repo=REPO, home=HOME, base=prefix, lang=lang, locale='zh-CN' if zh else 'en',
        alternate='../' if zh else 'zh/', canonical=HOME + ('zh/' if zh else ''),
        guide=f'{REPO}/blob/main/GUIDE' + ('.zh-CN.md' if zh else '.md'),
        tabs='\n                '.join(tabs), first=escape(views['overview'][0]),
        caption=escape(views['overview'][1]),
    )
    for url in re.findall(r'(?:src|href)="([^"]+)"', page):
        if url.startswith('#') and f'id="{url[1:]}"' not in page:
            raise ValueError(f'Unknown section: {url}')
        if url.startswith(('https://', '#')):
            continue
        if not (folder / url.split('#')[0]).exists():
            raise ValueError(f'Missing website asset: {url}')
    (folder / 'index.html').write_text(page, encoding='utf-8')


def main():
    links = release_links(json.loads(Path(sys.argv[1]).read_text(encoding='utf-8')))
    assets = OUT / 'assets'
    assets.mkdir(parents=True, exist_ok=True)
    for name in ('GNSScope.svg', 'about-night.png'):
        shutil.copyfile(ROOT / 'crates/gnsscope/assets' / name, assets / name)
    for name in ('brands.svg', 'inter-latin.woff2', 'inter-LICENSE.txt'):
        shutil.copyfile(SITE / 'assets' / name, assets / name)
    for name in ('site.css', 'preview.js'):
        shutil.copyfile(SITE / name, OUT / name)
    render('zh', links)
    render('en', links)
    print(f"Built English and Chinese pages for {links['tag']} in {OUT}")


if __name__ == '__main__':
    main()
