# Security policy

Report vulnerabilities through the [private form](https://github.com/rodrigoAdones/repo-brief/security/advisories/new), not in a public issue. Include the version, the steps to reproduce it and what an attacker could do.

Fixes go into the latest published version.

repo-brief reads repositories that may not be trusted. These count as vulnerabilities:

- Running code from the scanned repository, or using the network.
- Reading or writing files outside the scanned repository.
- Text from a repository that reaches `AGENTS.md` and could give instructions to an agent.
