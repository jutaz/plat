# Releasing `@jutaz/plat`

This document describes what `.github/workflows/node-publish.yml` does and the
steps only the package owner can perform on npm and GitHub. The workflow itself
is manual (`workflow_dispatch`): it defaults to a dry run and publishes nothing
unless `dry-run` is set to `false`.

## What the workflow does

1. **`version` job** (ubuntu-22.04): checks that `node/package.json` and
   `rust/crates/dxf-node/Cargo.toml` agree on the version, then runs
   `npm version` to compute the release version from the `version` input
   (`patch`, `minor`, `major`, or a literal such as `0.2.0`).
2. **`build` job** (matrix of five platforms): builds and tests the native
   binding on each target, then uploads only that platform's `.node` file.
3. **`publish` job** (ubuntu-22.04): downloads all five `.node` files, stages
   them into `npm/<platform>/`, applies the version to every package and wires
   `optionalDependencies`, then publishes the five platform packages followed by
   `@jutaz/plat`. Both publish steps pass `--provenance`. The version bump is
   applied in the runner only; it must be committed to `node/package.json` and
   `rust/crates/dxf-node/Cargo.toml` afterwards.

## Owner-only steps (npm + GitHub)

Trusted publishing uses GitHub OIDC and removes the need for long-lived npm
tokens, but it cannot create a brand-new package name. Each name must already
exist on the registry before a trusted publisher can be attached to it.

### 1. Own the scope

Create the `@jutaz` organization on npmjs.com (free for public packages) so the
scope belongs to you. Every package is scoped to `@jutaz`.

### 2. First publish of every package (once, with a token)

npm can only attach a trusted publisher to a package that already exists, so the
first version of each of the six packages must be published by hand with a
granular access token:

- `@jutaz/plat`
- `@jutaz/plat-darwin-arm64`
- `@jutaz/plat-darwin-x64`
- `@jutaz/plat-linux-arm64-gnu`
- `@jutaz/plat-linux-x64-gnu`
- `@jutaz/plat-win32-x64-msvc`

Publish a minimal placeholder (a `package.json` plus a README) from your own
machine with `npm publish --access public`. Scoped packages are private by
default, so `--access public` is required. Use a short-lived granular token
with publish access and 2FA bypass, because this step is non-interactive.

### 3. Configure a trusted publisher for each package

For each package on npmjs.com, open Settings, then Trusted Publisher, and add
a GitHub Actions publisher with these values (all case-sensitive; npm validates
them only at publish time):

| Field | Value |
| --- | --- |
| Organization or user | `jutaz` |
| Repository | `plat` |
| Workflow filename | `node-publish.yml` |
| Environment | *(leave empty, or set an `npm` environment and lock it to `main`)* |
| Allowed actions | `npm publish` |

Alternatively, with npm 11.15.0 or later and 2FA enabled on your account:

```sh
npm trust github @jutaz/plat --file node-publish.yml --repo jutaz/plat --allow-publish
```

Repeat for each platform package. A package can have only one trusted publisher;
to replace one, list it with `npm trust list`, revoke it with
`npm trust revoke --id <id>`, then create the new one.

The trusted publisher configuration must complete its first successful publish
within two days, otherwise it expires and must be recreated.

### 4. Turn off token access

Once trusted publishing works, restrict the packages to require 2FA and disallow
tokens in each package's Settings (Publishing access). The trusted publisher
continues to work because it uses OIDC tokens.

### 5. Lock publishing to `main` (optional but recommended)

Create a GitHub environment (for example `npm`) that only allows deployments
from `main`, name it in both the trusted publisher configuration and the
`publish` job, and add `environment: npm` to that job. A workflow edited on
another branch cannot use the environment and cannot publish.

### 6. Run a dry run

Dispatch `node-publish` with `version` set to `0.1.0` and `dry-run` set to
`true`. This builds, tests and runs `npm publish --dry-run` without writing to
the registry. Publish nothing, push no tags, and do not touch `master` or
`lane/upstream-sync`.

## Notes

- `node/package.json`'s `repository.url` must exactly match the GitHub
  repository (`git+https://github.com/jutaz/plat.git`) for trusted publishing
  to accept the publish.
- The workflow requires npm 11.5.1 or later and Node 22; it installs the
  latest npm in the `publish` job.
- The `publish` job needs `id-token: write` (already set) so GitHub can issue
  the OIDC token.
EOF
echo "written"