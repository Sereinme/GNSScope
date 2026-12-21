# GNSScope issue tracking

Use [GitHub Issues](https://github.com/Sereinme/GNSScope/issues) for tasks, defects, decisions, assignees, discussion and completion. [Milestones](https://github.com/Sereinme/GNSScope/milestones) group the phases. The [roadmap](../roadmap.md) and [Chinese acceptance criteria](../roadmap.zh-CN.md) retain the original context. Update status on GitHub so the documents and local scratch files do not become competing queues.

## Find and publish work

- Search open and closed issues by number, original code and subject. Link an existing issue when scope and acceptance match. For a regression, link the original evidence and describe what changed.
- Track one independently verifiable outcome per issue. Include context, expected results or acceptance criteria, relevant data and configuration, source links and any dependencies. Use commit permalinks for source evidence. Summarize local-only results and keep private files and machine paths off the public tracker.
- Assign the relevant milestone. Use `roadmap` for plan items and add `bug`, `enhancement`, `verification`, `performance`, `documentation` or `release` as applicable. Preserve a documented priority and use [triage labels](triage-labels.md) for unresolved scope or missing evidence. Assign only a confirmed owner.
- Use the issue number or URL to fetch the body, state, milestone, assignees and comments. Cite related issues by number. Post updates and verification evidence on the issue when authorized. Close the issue after its own criteria are met and leave any independent gaps open.

## Wayfinding and older records

Keep the map, notes, decisions and unresolved questions in a parent issue or linked specification. Give each independent question its own issue with its type, dependencies and link back to the map. Link blockers through GitHub relationships or a `Blocked by` list. Start with an open, unassigned issue with no unresolved blockers. Claim it with an assignee, then record the answer and link the supporting evidence before resolving it.

Older `.scratch/<feature-slug>/spec.md`, `map.md` and `issues/<NN>-<slug>.md` files may still provide source material. Preserve their original identifiers, questions, decisions, dependencies, answers and comments when importing them. Check the live tracker before creating an issue.
