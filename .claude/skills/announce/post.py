import argparse
import json
import os
import sys
import time
import urllib.error
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
HOOKS = os.path.join(ROOT, ".claude", "webhooks.json")
TOKEN = os.path.join(ROOT, ".claude", "announce-bot.token")
API = "https://discord.com/api/v10"
COMPONENTS_V2 = 1 << 15
TEXT_LIMIT = 3800
ACCENTS = {"changelog": 0x57F287, "deprecations": 0xF0B232}
AGENT = "shade-announce/2.0"


def request(method, url, body=None, token=None):
    headers = {"User-Agent": AGENT}
    if token:
        headers["Authorization"] = "Bot " + token
    data = None
    if body is not None:
        headers["Content-Type"] = "application/json"
        data = json.dumps(body).encode()
    for _ in range(5):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, data=data, method=method, headers=headers), timeout=20) as response:
                raw = response.read()
                return response.status, json.loads(raw) if raw else None
        except urllib.error.HTTPError as error:
            raw = error.read() or b"{}"
            if error.code == 429:
                try:
                    wait = float(json.loads(raw).get("retry_after", 2.0))
                except ValueError:
                    wait = 2.0
                time.sleep(min(wait, 30.0))
                continue
            try:
                detail = json.loads(raw)
            except ValueError:
                detail = {}
            return error.code, detail
    return 429, {}


def load_hook(kind):
    try:
        with open(HOOKS) as handle:
            url = json.load(handle).get(kind, "")
    except FileNotFoundError:
        sys.exit("missing .claude/webhooks.json")
    if not url.startswith("https://discord.com/api/webhooks/"):
        sys.exit(f"no valid '{kind}' webhook in .claude/webhooks.json")
    return url


def load_token():
    try:
        with open(TOKEN) as handle:
            return handle.read().strip() or None
    except FileNotFoundError:
        return None


def hook_channel(url):
    hook_id, hook_token = url.rstrip("/").split("/")[-2:]
    status, body = request("GET", f"{API}/webhooks/{hook_id}/{hook_token}")
    if status != 200:
        sys.exit(f"webhook lookup failed with HTTP {status}")
    return body["channel_id"]


def sections(text):
    parts = []
    current = []
    for line in text.splitlines():
        if line.startswith("## ") and current:
            parts.append("\n".join(current).strip())
            current = []
        current.append(line)
    if current:
        parts.append("\n".join(current).strip())
    pieces = []
    for part in parts:
        while len(part) > TEXT_LIMIT:
            cut = part.rfind("\n", 0, TEXT_LIMIT)
            cut = cut if cut > 0 else TEXT_LIMIT
            pieces.append(part[:cut].strip())
            part = part[cut:].strip()
        if part:
            pieces.append(part)
    return pieces


def messages(kind, title, text, links, footer):
    blocks = sections(text)
    groups = []
    current = []
    size = len(title) + len(footer)
    for block in blocks:
        if current and size + len(block) > TEXT_LIMIT:
            groups.append(current)
            current = []
            size = 0
        current.append(block)
        size += len(block)
    if current:
        groups.append(current)
    out = []
    for index, group in enumerate(groups):
        items = []
        if title:
            heading = f"# {title}" if index == 0 else f"# {title} ({index + 1}/{len(groups)})"
            items.append({"type": 10, "content": heading})
            items.append({"type": 14, "divider": True, "spacing": 1})
        for position, block in enumerate(group):
            if position:
                items.append({"type": 14, "divider": True, "spacing": 1})
            items.append({"type": 10, "content": block})
        last = index == len(groups) - 1
        if last and footer:
            items.append({"type": 14, "divider": False, "spacing": 1})
            items.append({"type": 10, "content": f"-# {footer}"})
        container = {"type": 17, "accent_color": ACCENTS[kind], "components": items}
        components = [container]
        if last and links:
            buttons = [{"type": 2, "style": 5, "label": label[:80], "url": url} for label, url in links[:5]]
            components.append({"type": 1, "components": buttons})
        out.append({"flags": COMPONENTS_V2, "components": components, "allowed_mentions": {"parse": []}})
    return out


def parse_links(values):
    links = []
    for value in values:
        label, sep, url = value.partition("=")
        if not sep or not url.startswith("https://"):
            sys.exit(f"bad --link '{value}', use Label=https://...")
        links.append((label.strip(), url.strip()))
    return links


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("kind", choices=["changelog", "deprecations"])
    parser.add_argument("file")
    parser.add_argument("--title", default="")
    parser.add_argument("--footer", default="")
    parser.add_argument("--link", action="append", default=[])
    parser.add_argument("--entries", action="store_true")
    parser.add_argument("--no-publish", action="store_true")
    parser.add_argument("--webhook", action="store_true")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()
    with open(args.file) as handle:
        text = handle.read().strip()
    if args.entries:
        start = text.find("\n## ")
        text = text[start + 1:].strip() if start >= 0 else ""
    if not text:
        sys.exit("nothing to post")
    payloads = messages(args.kind, args.title, text, parse_links(args.link), args.footer)
    if args.dry_run:
        for index, payload in enumerate(payloads, 1):
            print(f"--- message {index}/{len(payloads)} ---")
            print(json.dumps(payload, indent=2))
        return
    hook = load_hook(args.kind)
    token = None if args.webhook else load_token()
    if token:
        channel = hook_channel(hook)
        status, info = request("GET", f"{API}/channels/{channel}", token=token)
        announcement = status == 200 and info.get("type") == 5
        for index, payload in enumerate(payloads, 1):
            status, sent = request("POST", f"{API}/channels/{channel}/messages", payload, token)
            if status != 200:
                sys.exit(f"message {index}/{len(payloads)} failed with HTTP {status}: {sent.get('message', '') if isinstance(sent, dict) else ''}")
            if announcement and not args.no_publish:
                status, _ = request("POST", f"{API}/channels/{channel}/messages/{sent['id']}/crosspost", token=token)
                if status != 200:
                    print(f"message {index} posted but publishing failed with HTTP {status}")
            time.sleep(0.6)
        published = announcement and not args.no_publish
        print(f"posted {len(payloads)} message(s) as the bot to the {args.kind} channel" + (" and published them" if published else ""))
        return
    for index, payload in enumerate(payloads, 1):
        status, sent = request("POST", hook + "?wait=true&with_components=true", payload)
        if status not in (200, 204):
            sys.exit(f"message {index}/{len(payloads)} failed with HTTP {status}: {sent.get('message', '') if isinstance(sent, dict) else ''}")
        time.sleep(0.6)
    print(f"posted {len(payloads)} message(s) through the {args.kind} webhook (not published: webhooks can't publish)")


if __name__ == "__main__":
    main()
