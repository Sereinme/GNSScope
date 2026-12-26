# GNSScope on GitHub Pages

The project site serves [English](https://sereinme.github.io/GNSScope/) and [Simplified Chinese](https://sereinme.github.io/GNSScope/zh/) as static HTML. The [Pages workflow](../.github/workflows/pages.yml) builds pull requests for review. It publishes from `main` after site changes, a successful tagged release or a manual run. A manually dispatched release candidate leaves the website unchanged.

## Local preview

Run these commands from the repository root with Python 3.9+ and an authenticated GitHub CLI.

```sh
mkdir -p target
gh api repos/Sereinme/GNSScope/releases/latest > target/pages-release.json
python3 -B site/build.py target/pages-release.json
python3 -m http.server 8000 --bind 127.0.0.1 --directory target/pages
```

Open `http://127.0.0.1:8000/GNSScope/`. Check both languages at phone and desktop widths, keyboard navigation, zoom, eight preview views and direct package links. The builder checks all six versioned filenames and `SHA256SUMS` before publishing. If the release format changes, update the file mapping in `build.py` and both sets of installation notes. The public site makes no API requests.

## Assets

- The icon and orbital illustration come from the [desktop assets](../crates/gnsscope/assets/). The 16 lossless WebP captures show the v0.8.5 Apple silicon build's built-in simulation in English and Chinese. Each uses an isolated empty library, dark theme, 1440 × 852 window at 2×, G16 selected at 4.000 s. When refreshing, check the native tab rectangles against `.tabs` in `site.css` and the Runs sidebar width in `preview.js`.
- [Inter](https://github.com/rsms/inter) Latin variable weight from `@fontsource-variable/inter` 6.0.0 is distributed under the [SIL Open Font License](assets/inter-LICENSE.txt). The four brand marks come from [Simple Icons 11.15.0](https://github.com/simple-icons/simple-icons/tree/11.15.0) under [CC0](https://creativecommons.org/publicdomain/zero/1.0/). All assets are served by the project site.
