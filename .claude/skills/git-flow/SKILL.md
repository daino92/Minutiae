---
name: git-flow
description: The git flow rules of the Minutiae repository. Use before creating a branch, committing, merging, releasing or hotfixing, and whenever deciding where a change belongs.
---

# Git flow

We use plain `git`; the `git-flow` CLI is not required.

## Branches

| Branch | Starts from | Merges into | Purpose |
|---|---|---|---|
| `main` | n/a | n/a | Released code only. Every merge is tagged. |
| `develop` | `main` | n/a | Integration of finished work. |
| `feature/<kebab-name>` | `develop` | `develop` | One self-contained change. |
| `release/<x.y.z>` | `develop` | `main` and `develop` | Version bump, changelog, fixes only. |
| `hotfix/<x.y.z>` | `main` | `main` and `develop` | Urgent fix of a released version. |

## Rules

1. Never commit directly to `main` or `develop`. Documentation and skills go through a feature branch too.
2. Merge with `--no-ff`, so each feature stays visible in the history.
3. Run every check in the `rust-best-practices` skill before a merge. A red check blocks it.
4. Never rewrite or force-push `main` or `develop`.
5. Delete a feature branch after it is merged.
6. Push, release and tag only when the owner asks for it.
7. The repository is public. Before each commit, read `git diff --cached` for keys, internal host names, recordings and transcripts.

## Commits

[Conventional Commits](https://www.conventionalcommits.org): `type(scope): summary`, imperative, at most 72 characters.

- Types: `feat`, `fix`, `refactor`, `perf`, `test`, `docs`, `build`, `ci`, `chore`.
- One logical change per commit. Each commit builds.
- The body explains why, when the summary does not.

## Feature

```bash
git switch develop
git switch -c feature/<name>
# work, commit, run the checks
git switch develop
git merge --no-ff feature/<name>
git branch -d feature/<name>
```

## Release

```bash
git switch -c release/<x.y.z> develop
# set the workspace version in Cargo.toml, describe it in CHANGELOG.md, run the checks, commit
git switch main
git merge --no-ff release/<x.y.z>
git tag -a v<x.y.z> -m "v<x.y.z>"
git switch develop
git merge --no-ff release/<x.y.z>
git branch -d release/<x.y.z>
```

Pushing the tag builds the Windows app and publishes it under Releases, with that part of the changelog.

A hotfix follows the release steps, starting from `main`. Versions follow [SemVer](https://semver.org).
