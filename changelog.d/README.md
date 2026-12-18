# CHANGELOG entries waiting to be gathered

Until release 1.2.0 a pull request adds its CHANGELOG lines here, in one new file, instead of editing `CHANGELOG.md`.

- **Name**: the branch name with `/` turned into `-`, in lower case, ending in `.md`: `fix/blob-names` writes
  `fix-blob-names.md`.
- **Content**: a section heading, `### New`, `### Improved`, `### Removed`, `### Fixed` or `### Known issues`, a blank
  line, and the entries exactly as they appear in `CHANGELOG.md`. A file may hold several sections.

```markdown
### Fixed

- **Import files** lists a NAS folder with more than 1000 files.
```

`scripts/changelog.sh check` checks the files, and `scripts/check.sh` and Lint run it. Before a release,
`scripts/changelog.sh gather` moves the entries under `## Unreleased` in `CHANGELOG.md` and deletes the files;
`--dry-run` prints what it would add.

## Reverting after 1.2.0

Run `scripts/changelog.sh gather`, delete `changelog.d/` and `scripts/changelog.sh`, and remove the lines that name
them from `scripts/check.sh`, `.github/workflows/lint.yml`, `.github/RELEASE_CHECKLIST.md`,
`.github/pull_request_template.md` and `CONTRIBUTING.md` (step 5 of Changing the code, step 1 of Making a release, and
the deviation).
