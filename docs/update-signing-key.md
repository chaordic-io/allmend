# Setting up the update signing key

The desktop app installs an update only if the update is signed with Allmend's update key and the
signature names that exact version (SPEC R-3.6.168). The release workflow signs every update in
the `sign` job of `.github/workflows/release.yml`. That job is the only one given the key, and it
runs only for a version tag, in the GitHub environment `release` (decision
`2026-12-11-the-update-key-is-given-to-one-signing-job-in-a-tag-only-env`). Until the steps below
are done, a tagged release fails at the signing step and nothing is published.

This page holds the steps only. The key itself is never in git.

## The files

They are in the git-ignored folder `allmend-private/update-key/`:

| File | What it is | Where it goes |
|---|---|---|
| `allmend-update.key` | The private key (encrypted, base64 text) | GitHub secret `TAURI_SIGNING_PRIVATE_KEY` |
| `allmend-update.key.password` | The private key's password | GitHub secret `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` |
| `allmend-update.key.pub` | The public half | Already in `app/src-tauri/tauri.conf.json` (`plugins.updater.pubkey`); GitHub doesn't need it |

## 1. Back the key up

Keep a copy of all three files somewhere safe outside this machine, such as a password manager.
**If the private key or its password is lost, apps already installed can never accept another
update**: their users would have to download a new version by hand.

## 2. Create the `release` environment

In the repository on GitHub:

1. **Settings → Environments → New environment**, name it `release`, and press **Configure
   environment**.
2. Under **Deployment branches and tags**, choose **Selected branches and tags**, then **Add
   deployment branch or tag rule**: type **Tag**, pattern `v*`. This way only a version tag's run
   can reach the key, never a branch or a pull request.

## 3. Add the two secrets to the environment

Add them under the environment's **Environment secrets**, not as repository secrets, so no other
job can read them. Paste each file's whole contents as the value. Each file is one line without a
trailing newline; don't decode the key.

| Secret | Value |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | contents of `allmend-update.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | contents of `allmend-update.key.password` |

Or, from the repository root with the GitHub CLI once the environment exists:

```sh
gh secret set TAURI_SIGNING_PRIVATE_KEY --env release < allmend-private/update-key/allmend-update.key
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --env release < allmend-private/update-key/allmend-update.key.password
```

## 4. Check it on the next release

Push a version tag as usual. In the workflow run:

- the `sign` job passes, and
- the release has `latest.json` and a `.sig` file for the AppImage, the Mac `.app.tar.gz` and the
  `.msi` attached.

The app sees an update only once its release is published: a draft doesn't count.

## If the key has to change

A new key means apps signed for the old one can't accept updates signed with the new one. Their
users install the next version by hand once. Change it only if the old key is lost or leaked:

1. `cd app && npx tauri signer generate -w ../allmend-private/update-key/allmend-update.key`, and
   choose a password. Save it in `allmend-update.key.password` without a trailing newline.
2. Put the new `allmend-update.key.pub`'s contents in `plugins.updater.pubkey` in
   `app/src-tauri/tauri.conf.json`, and commit that.
3. Repeat steps 1 and 3 above with the new files.
4. Say in the next release notes that this version has to be installed by hand.
