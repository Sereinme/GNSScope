# GNSScope release checklist · 发行检查

The [release workflow](../../.github/workflows/release.yml) uses `GNSScope <tag>` as the public title and `docs/releases/<tag>.md` as the body. For example, the title for `v0.8.9` is **GNSScope v0.8.9**. Start from the [bilingual release notes](v0.8.9.md). Keep the title out of the body.

## Write and preview

- Open with a short summary in English and Simplified Chinese. The [desktop updater](../../crates/gnsscope/src/updates.rs) joins the first three nonempty lines and displays up to 200 characters. Keep links, images and Markdown formatting below those lines.
- Keep `## English` and `## 简体中文` as stable link targets. Lead with changes that affect users, then group improvements and fixes. Link each entry to its pull request. Omit empty sections.
- Explain upgrade steps, changes to defaults, data compatibility and known limitations in each language. Link the backup instructions and validation report at the release tag. Distinguish observed results on real recordings from synthetic results and identify research-only settings.
- Share one download table across both languages. Link to the exact versioned assets and `SHA256SUMS`. State platform requirements and signing status. Link the comparison with the previous stable tag.

Preview the summary in the previous updater in both languages and both themes at the minimum and normal settings sizes. Check truncation, scrolling and action buttons. Confirm the version in the desktop manifest, lockfile, About, package metadata and proposed tag. Check document anchors and exact filenames before the tag push. Links to the new release assets become testable after publication.

## Candidate and tag

1. Run the relevant [QA groups](../qa.md#choose-checks). Record missing data and [physical-device checks](../qa.md#device-checks) separately. Keep completed runs, the original IQ and both L5 archive streams intact.
2. Use the manual workflow for a candidate. Record the source commit, workflow run and attempt. Inspect both macOS DMGs, the Windows installer and ZIP, and the Linux DEB and tar.gz. Verify the executable version, architecture, signatures, bundled documentation and smoke results for each package. Check installed upgrades and restart on all four targets. Keep candidate hashes in their own table.
3. After review and merge, verify the intended stable commit and tag. Pushing the release tag triggers publication. Record the tag workflow's exact run and attempt. Review its version, four platform jobs and publication result. If GitHub reruns only failed jobs, record which attempt produced each archive and which published the release. Preserve the tagged source and published packages when adding later evidence.

On macOS, [the packaging script](../../scripts/package-macos-release.sh) retries `hdiutil create` only for the exact `hdiutil: create failed - Resource busy` diagnostic. It waits one second before the second attempt and two seconds before the third. Record any retries in the candidate evidence. Other creation errors and verification failures stop the build immediately. A failed build leaves any earlier DMG in place. Only use the path printed by a successful invocation.

## Verify public downloads

From a checkout with the [read-only verifier](../../scripts/verify_release.py) and a current authenticated `gh`, supply the reviewed source commit. This example checks [0.8.9](../validation/0.8.9/README.md#public-checksums--正式包校验值) even after another release takes its place.

```sh
python3 -B scripts/verify_release.py --tag v0.8.9 --commit baf4c3e31ecdf626aaa0987c448a3ae8f22145e2
```

Add `--require-latest` when checking a newly published release. With a trusted local tag, omit `--commit`. The verifier downloads all six packages and `SHA256SUMS` into a new `target/qa/` directory, validates names, sizes and hashes, then runs `gh attestation verify` on each package. It checks the tag, source, workflow, GitHub-hosted runner and complete subject set. Review `summary.json`, `release.json` and `attestations/`. The command does not launch the downloads.

Compare the public files byte for byte with the tagged Actions artifacts. Match the public body to the tagged Markdown and follow all links. Test the previous updater in disposable installations, including both download routes, checksum fallback, failed launch, rollback and successful restart. Verify separate V01 and V02 library copies with the [upgrade procedure](../qa.md#replay-and-upgrades). Record the stable checksums, evidence, outstanding gaps and issue links in the [validation index](../validation/0.8.9/README.md).

发布后先核对正式标签、标题、双语正文和下载链接，再核验六个安装包与校验清单。候选记录和正式记录分开保存。回退前另存升级后的整套库，旧版只打开升级前备份的副本。校验失败时保留该轮日志、摘要和未完成的下载，排查原因后用新目录复验。
