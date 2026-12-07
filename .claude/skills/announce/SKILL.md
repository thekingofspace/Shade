---
name: announce
description: Post Shade release announcements to the owner's Discord webhooks. After a release is published, post its changelog to the changelog webhook, and post anything the release deprecates to the deprecations webhook. Use as the last step of every release, or when the owner asks to announce a changelog or a deprecation.
---

# Announcing releases

Shade has two Discord webhooks for release news:

| Key | Gets |
| --- | --- |
| `changelog` | The changelog of every published release. |
| `deprecations` | Every API, class, property, method or file format that a published release deprecates. |

The URLs live in `.claude/webhooks.json` (`{"changelog": "...", "deprecations": "..."}`). That file is git-ignored and private: never commit it, print it, paste it into chat or Discord, or copy it anywhere else. Anyone holding a URL can post as the webhook.

## When to post

- **Changelog:** right after `gh release create` succeeds (step 6 of the `release` skill), and only for a published release, not a draft or prerelease, unless the owner asks.
- **Deprecations:** in the same release, if `pending-deprecations.md` lists anything, or the release deprecates something new. After posting, move the posted entries from `pending-deprecations.md` to `posted-deprecations.md` with the version.
- Posting is outward-facing. Only post as part of a release the owner asked to publish, or when they ask for an announcement.

## Writing the changelog

Write it for players and game developers, not engine maintainers. Use short sections with bullets, such as:

- New
- Improved
- Fixed
- Deprecated, with a link to the deprecations post

Lead each bullet with the feature name. Say what users can now do, not how it was built. Leave out internal refactors and test-only changes. Include the version and a link to the GitHub release.

## Writing a deprecation

For each item give:
- what is deprecated
- the replacement
- whether it still works and until when, if known
- a one-line migration hint

## Posting

`post.py` builds **Components V2** messages: a coloured container (green for changelogs, amber for deprecations) holding the title, one text block per `## ` section with dividers between them, an optional `-#` footer, and up to 5 link buttons. It disables mentions, splits anything over about 3800 characters into numbered messages, and never prints a URL or token.

- **The bot (default):** the ShadeBot token lives in `.claude/announce-bot.token`, git-ignored and mode 600. Like the webhooks, never print, commit or send it.
  - The bot looks up each webhook's channel, posts there as itself, and **publishes** (crossposts) the message, because both channels are announcement channels. Publishing is how following servers get it.
  - `--no-publish` skips the publish step.
- **The webhook fallback:** `--webhook` posts through the webhook with `with_components=true` instead. Use it when the bot can't post. Webhooks can't publish.

```bash
python3 -I .claude/skills/announce/post.py changelog notes.md --title "Shade 0.3.0" --footer "Released 2026-12-10" --link "Release=https://github.com/thekingofspace/Shade/releases/tag/v0.3.0"
python3 -I .claude/skills/announce/post.py deprecations .claude/skills/announce/pending-deprecations.md --entries --title "Deprecated in Shade 0.3.0"
python3 -I .claude/skills/announce/post.py changelog notes.md --title "Shade 0.3.0" --dry-run
```

- `--entries` drops the ledger's header and posts only the `## ` entries.
- Write a clean post file for the notice instead when the ledger wording is too internal.
- Use `--dry-run` first: it prints the exact JSON payloads. Then post.
- A failed post prints the HTTP status and Discord's message. Fix it and post again. Don't post duplicates.
- Discord allows 10 publishes per channel per hour.
