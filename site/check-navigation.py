"""Optional browser checks for a local Pages build. See site/README.md."""

import argparse
import json
import sys
from pathlib import Path

from playwright.sync_api import sync_playwright


WIDTHS = (320, 360, 375, 380, 381, 390, 430, 540, 600, 601, 720, 721, 768, 920, 921,
          966, 1024, 1030, 1031, 1150, 1151, 1280, 1440, 1920)


def layout(page, base):
    for path in ('', 'guide/', 'tutorial/', 'changelog/'):
        page.goto(base + path)
        page.evaluate('document.fonts.ready')
        for width in WIDTHS:
            page.set_viewport_size(dict(width=width, height=844))
            if path:
                page.wait_for_function('document.querySelector(".toc").open === (innerWidth > 920)')
            problems = page.evaluate('''() => {
              const problems = [];
              const rect = sel => document.querySelector(sel).getBoundingClientRect();
              if (document.documentElement.scrollWidth > innerWidth) problems.push('horizontal scroll');
              const wide = innerWidth > 920;
              if (rect('.brand').right > rect(wide ? 'nav' : '.tools').left ||
                  wide && rect('nav').right > rect('.tools').left) problems.push('header overlap');
              const targets = 'header a, header button, .controls button, .routes label, .packages a, .checks a, .guide-heading a';
              for (const node of document.querySelectorAll(targets)) {
                if (node.offsetWidth && (node.offsetHeight < 44 || node.offsetWidth < 44))
                  problems.push(node.outerHTML.slice(0, 80));
              }
              return problems;
            }''')
            assert not problems, (page.url, width, problems)
        assert page.evaluate('getComputedStyle(document.documentElement).scrollBehavior') == 'auto'


def desktop(page, base, other, release, history, out):
    page.set_viewport_size(dict(width=1440, height=844))
    page.goto(base)
    # With the default macOS WebKit preference, Option+Tab includes links.
    webkit = page.context.browser.browser_type.name == 'webkit'
    page.keyboard.press('Alt+Tab' if webkit and sys.platform == 'darwin' else 'Tab')
    assert page.locator('.skip:focus-visible').count()
    page.locator('nav a[href="#workbench"]').press('Enter')
    page.wait_for_url(base + '#workbench')
    tabs = page.locator('.tabs a')
    tabs.first.focus()
    for key, index in [('End', 7), ('Home', 0)] + [('ArrowRight', i % 8) for i in range(1, 9)]:
        page.keyboard.press(key)
        assert tabs.nth(index).evaluate('e => e.matches(":focus-visible[aria-current=true]")')
        page.evaluate('document.querySelector("#shot").decode()')
        assert page.locator('.view strong').inner_text() == tabs.nth(index).text_content()
    page.locator('.expand').press('Enter')
    page.locator('dialog[open]').wait_for()
    page.keyboard.press('Escape')
    page.locator('dialog').wait_for(state='hidden')
    assert page.locator('.expand:focus').count()
    page.locator('nav a[href="#downloads"]').press('Enter')
    page.wait_for_url(base + '#downloads')
    page.locator('nav a[aria-current="location"][href="#downloads"]').wait_for()
    page.screenshot(path=out / 'downloads.png')
    assert page.locator('#download-title span').inner_text() == release['tag_name']
    urls = sorted(a['browser_download_url'] for a in release['assets'])
    files = page.locator('.packages a, .checks a:first-child')
    assert files.evaluate_all('items => items.map(a => a.href).sort()') == ['https://gh-proxy.com/' + u for u in urls]
    page.locator('.routes input').first.press('ArrowRight')
    assert files.evaluate_all('items => items.map(a => a.href).sort()') == urls
    page.locator('.language').press('Enter')
    page.wait_for_url(other + '#downloads')
    for doc, section in [('guide/', 'tracking'), ('changelog/', 'v0.8.5')]:
        page.goto(base + doc + '#' + section)
        for target in (other, base):
            page.wait_for_function('h => document.querySelector(".language").hash === h', arg='#' + section)
            page.locator('.language').press('Enter')
            page.wait_for_url(target + doc + '#' + section)
            assert page.locator('article :target').count()
    releases = {r['tag_name']: r['html_url'] for group in history for r in group
                if not r['draft'] and not r['prerelease']}
    assert page.locator('.history h2').evaluate_all('''hs => Object.fromEntries(
        hs.map(h => [h.id, h.nextElementSibling.nextElementSibling.href]))''') == releases


def mobile(page, base, out):
    page.goto(base)
    page.locator('.menu').tap()
    assert page.locator('nav a').evaluate_all('items => items.every(e => e.offsetHeight >= 44)')
    page.screenshot(path=out / 'menu.png')
    page.keyboard.press('Escape')
    assert page.locator('.menu:focus[aria-expanded="false"]').count()
    page.locator('.menu').tap()
    page.locator('nav a[href="guide/"]').tap()
    page.wait_for_url(base + 'guide/')
    page.locator('.toc summary').tap()
    page.locator('.chapters a[href="#tracking"]').tap()
    page.wait_for_url(base + 'guide/#tracking')
    assert page.locator('.toc[open]').count() == 0
    page.wait_for_function('''document.querySelector(':target').getBoundingClientRect().top >=
        document.querySelector('aside').getBoundingClientRect().bottom - 1''')
    page.locator('.toc summary').tap()
    page.locator('.search input').fill('LabSat')
    page.locator('.result').first.focus()
    page.keyboard.press('Escape')
    assert page.locator('.toc:not([open]) summary:focus').count()
    page.locator('.guide-heading a').tap()
    page.wait_for_url(base + '#downloads')
    page.locator('.routes label').last.tap()
    assert page.locator('#downloads a[href^="https://github.com/Sereinme/GNSScope/releases/download/"]').count() == 7


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('release', type=Path)
    parser.add_argument('history', type=Path)
    parser.add_argument('--base', default='http://127.0.0.1:8000/GNSScope/')
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    release, history = (json.loads(file.read_bytes()) for file in (args.release, args.history))
    args.out.mkdir(parents=True)
    with sync_playwright() as api:
        for engine in (api.chromium, api.webkit):
            browser = engine.launch()
            for lang in ('en', 'zh'):
                base, other = args.base, args.base + 'zh/'
                if lang == 'zh':
                    base, other = other, base
                out = args.out / engine.name / lang
                errors = []
                for touch in (False, True):
                    page = browser.new_page(viewport=dict(width=390 if touch else 1440, height=844),
                                            is_mobile=touch, has_touch=touch, reduced_motion='reduce',
                                            color_scheme='light' if touch else 'dark')
                    page.set_default_timeout(8000)
                    page.on('pageerror', lambda error: errors.append(str(error)))
                    page.on('response', lambda r: errors.append(r.url) if r.status >= 400 else None)
                    if touch:
                        mobile(page, base, out)
                    else:
                        layout(page, base)
                        desktop(page, base, other, release, history, out)
                    page.close()
                assert not errors, errors
                print(engine.name, browser.version, lang, len(WIDTHS), 'widths, keyboard and touch passed')
            browser.close()


if __name__ == '__main__':
    main()
