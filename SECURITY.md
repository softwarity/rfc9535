# Security policy

`rfc9535` is meant to evaluate queries and documents from untrusted
sources: a panic, a stack overflow, or an evaluation whose time or memory
escapes `Limits` is a security issue, as is a query that selects what RFC
9535 says it must not.

## Reporting a vulnerability

Report it privately, through GitHub's
[private vulnerability reporting](https://github.com/softwarity/rfc9535/security/advisories/new),
with the query, the document and the limits that show it. Do not open a
public issue. You will get an answer within a week; a fix is released as a
new version, with an advisory.

## Supported versions

Only the latest published version receives fixes.
