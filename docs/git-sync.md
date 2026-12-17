# Git sync

Git sync, template export and OpenAPI refresh load all outstanding request details before comparing or sharing a collection. If a saved request is missing or unreadable, the operation stops before publishing a partial snapshot.

Use one branch per workspace and a separate RustSomnia profile on each computer. For public examples, use the redacted Git template export instead.

1. Install Git. Check the name and email in your global Git configuration. Both will be visible in the commit history.
2. Choose a trusted HTTPS repository with push access, or create a local bare repository with `git init --bare collections.git`. Use the absolute path for a local repository. On Windows, sign in to the HTTPS host with Git Credential Manager first. Sync cannot open a sign-in prompt or follow redirects.
3. Press `Ctrl+Shift+P`, choose `Git sync` and enter the repository and a name such as `orders`. This selects the branch `rustsomnia/orders`.
4. On the first computer, save a collection and choose `New key`. Copy the key into a password manager and clear the clipboard. On another computer, open an empty workspace and enter the same repository, name and key.
5. Choose `Enable encrypted sync`. The first exchange starts immediately. Close the dialog to keep syncing every 20 seconds. Click the status in the footer to check the revision, sync now or stop.

While the local collection is unchanged, the timer checks the branch head without copying or encoding the collection. A remote change triggers a full exchange. Reconnecting always verifies the key again.

Stopping sync, leaving the workspace or quitting the app drops the key. Enter it again to reconnect. Keep a separate backup. The key cannot be recovered from Git.

## What travels

The only file on the branch is `collection.enc`. AES-256-GCM protects a snapshot of all saved folders and requests, including inline passwords, tokens and bodies. The branch name and parent revision are authenticated with the snapshot. Git still exposes commit metadata, file sizes and timing. Anyone with the key and repository access can read the snapshots. A writer with the key can also change the requests you will run. Review changes before sending requests.

Environments, cookies managed by the client, history and transport profiles stay local. Use variables for credentials. A request with a binary or multipart file attachment prevents sync of the entire workspace. Snapshots are limited to 16 MiB and 10,000 items.

## Conflicts and recovery

Sync waits for saved, idle tabs before replacing local collections. If both copies changed, RustSomnia decrypts the shared ancestor, checks its digest and matches requests and folders by ID. Independent edits and separate additions can merge automatically. A changed destination combined with someone else's payload or credentials always needs review.

For conflicting edits, the panel shows the first affected ID prefix and field without any field values. For a field conflict, choose Keep local or Use remote for the displayed field. The next conflict appears before any changes are published. Independent edits are preserved. A change of destination and a concurrent change to the request data require choosing the complete destination and payload together.

Structural conflicts such as deleting a modified request still require choosing a full snapshot. The confirmation explicitly says when it will replace all saved collections. Back up local changes before replacing them. A new remote revision or local edit invalidates pending decisions.

For an access error or rejected push, check the repository and choose `Sync now`. A deleted branch, a rewritten history or a gap beyond the 256-commit ancestry check pauses sync. Inspect the history before reconnecting. To start over, use a fresh branch name and a new key.
