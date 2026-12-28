# GNSScope on GitHub Pages

The project site serves [English](https://sereinme.github.io/GNSScope/) and [Simplified Chinese](https://sereinme.github.io/GNSScope/zh/) as static HTML. The [Pages workflow](../.github/workflows/pages.yml) builds pull requests for review. It publishes from `main` after changes to the site, guides or screenshots, a successful tagged release or a manual run. A manually dispatched release candidate leaves the website unchanged.

## Local preview

Run these commands from the repository root with Python 3.11+ and an authenticated GitHub CLI.

```sh
python3 -m venv target/pages-env
target/pages-env/bin/python -m pip install --require-hashes --only-binary=:all: -r site/requirements.txt
gh api repos/Sereinme/GNSScope/releases/latest > target/pages-release.json
gh api --paginate --slurp 'repos/Sereinme/GNSScope/releases?per_page=100' > target/pages-history.json
target/pages-env/bin/python -B -m unittest discover -s site
target/pages-env/bin/python -B site/build.py target/pages-release.json target/pages-history.json
python3 -m http.server 8000 --bind 127.0.0.1 --directory target/pages
```

Open `http://127.0.0.1:8000/GNSScope/`. Check both languages at phone and desktop widths, keyboard navigation, zoom, the eight preview views, parameter search, tutorial links, version permalinks and both download routes.

Open `/GNSScope/zh/guide/#tracking` and `/GNSScope/changelog/#v0.8.5` in fresh tabs. Switch languages twice on each page. The section or version should stay selected even before the first click in the contents list.

For an optional local browser regression, leave the preview running. In a separate Python environment with Playwright and its Chromium and WebKit browsers installed, run the following command with a new output directory. The check exercises keyboard navigation, touch emulation, the two language switches, all four pages and both sets of download links. It does not download packages or test a physical phone.

```sh
python3 -B site/check-navigation.py target/pages-release.json target/pages-history.json --out target/qa/navigation-01
```

## Downloads and guides

The builder validates the six package URLs, their SHA-256 digests and the `SHA256SUMS` URL against GitHub's release metadata. Download links default to `https://gh-proxy.com/` followed by the original URL. Selecting GitHub direct removes that prefix for all seven downloads. The displayed hashes come directly from GitHub at build time. The public site makes no API requests. If the release format changes, update the file mapping in `build.py` and both sets of installation notes.

Edit [guide.en.md](guide.en.md) and [guide.zh.md](guide.zh.md) together for `/guide/` and `/zh/guide/`. Keep the same heading IDs in both languages. The eight view IDs also select the corresponding screenshots. Each three-column reference table provides a name, default or value, and purpose. Search links to the matching row. Check defaults against a fresh desktop draft and signal-specific configuration when the receiver changes.

[GUIDE.md](../GUIDE.md) and [GUIDE.zh-CN.md](../GUIDE.zh-CN.md) supply the longer `/tutorial/` pages. Reference links to their sections also serve as bookmarks for the previous guides. The build copies linked images and the demo from `docs/screenshots/`, groups the opening screenshot table into figures and checks local files and section anchors across all eight pages. Keep each set of screenshot titles, images and captions in three consecutive table rows.

## Changelog

The history comes from all pages of published stable `vX.Y.Z` GitHub releases sorted by publication time in UTC. `/releases/latest` determines the Latest badge and downloads. New versions use the plain English and Simplified Chinese opening lines before the first section in the [release notes](../docs/releases/README.md). [changelog.json](changelog.json) provides concise bilingual summaries for older or nonstandard notes. Each version links to the original GitHub release and has a shared fragment such as `#v0.8.5`. Drafts and prereleases stay off the site.

## Assets

- The icon and orbital illustration come from the [desktop assets](../crates/gnsscope/assets/). The 16 lossless WebP captures show the v0.8.5 Apple silicon build's built-in simulation in English and Chinese. Each uses an isolated empty library, dark theme, 1440 × 852 window at 2×, G16 selected at 4.000 s. When refreshing, check the native tab rectangles against `.tabs` in `site.css` and the Runs sidebar width in `preview.js`.
- [Inter](https://github.com/rsms/inter) Latin variable weight from `@fontsource-variable/inter` 6.0.0 is distributed under the [SIL Open Font License](assets/inter-LICENSE.txt). The four brand marks come from [Simple Icons 11.15.0](https://github.com/simple-icons/simple-icons/tree/11.15.0) under [CC0](https://creativecommons.org/publicdomain/zero/1.0/). All assets are served by the project site.
