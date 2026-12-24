# Writing GNSScope release notes

The [release workflow](../../.github/workflows/release.yml) sets the GitHub Release title to `GNSScope <tag>` and reads the body from `docs/releases/<tag>.md`. Use [v0.8.3](v0.8.3.md) as a starting point.

- Open with a short summary in English and Simplified Chinese. The [desktop updater](../../crates/gnsscope/src/updates.rs) joins the first three nonempty lines and displays up to 200 characters. Keep links, images and Markdown formatting below those lines.
- Keep `## English` and `## 简体中文` as stable link targets. Lead with changes that affect users, then group improvements and fixes. Link each entry to its pull request. Omit empty sections.
- Explain any upgrade steps, changes to defaults, data compatibility and known limitations. Link the backup instructions and validation report at the release tag.
- Share one download table across both languages. Link to the exact versioned assets and `SHA256SUMS`. State platform requirements and signing status. Link the comparison with the previous stable tag.

Before tagging, check the links and preview the updater summary. After publishing, verify the title, notes, downloads, hashes and build attestations against the tagged build.
