#!/bin/sh
# Remakes docs/screenshots from demo mode (T1K_DEMO), plus the social sizes.
#
# Runs the debug build against an isolated HOME (target/demo), in the background so it doesn't
# take focus, and captures each window by id. Needs ImageMagick (`magick`) for the social sizes.
# Usage: scripts/demo_screenshots.sh   (after `cargo build`)
set -eu
cd "$(dirname "$0")/.."
ROOT=$PWD
OUT=$ROOT/docs/screenshots
SOCIAL=$OUT/social
# Short: the agent socket path has a ~104-byte limit.
DEMO_HOME=$ROOT/target/demo
mkdir -p "$OUT" "$SOCIAL" "$DEMO_HOME"
swiftc -O -o "$ROOT/target/window_id" scripts/window_id.swift 2>/dev/null || true

# shot <file> <T1K_DEMO scene> [VAR=value ...]
shot() {
    name=$1 scene=$2
    shift 2
    env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin HOME="$DEMO_HOME" USER="$USER" SHELL=/bin/zsh LANG=en_US.UTF-8 \
        T1K_DEMO="$scene" T1K_DEBUG_BACKGROUND=1 "$@" ./target/debug/t1k >/dev/null 2>&1 &
    pid=$!
    sleep "${WAIT:-4}"
    id=$("$ROOT/target/window_id" "$pid")
    screencapture -x -o -l "$id" "$OUT/$name.png"
    # The quick terminal is a panel of its own, above other windows.
    if [ -n "${PANEL:-}" ]; then
        screencapture -x -o -l "$("$ROOT/target/window_id" "$pid" 101)" "$OUT/$PANEL.png"
    fi
    kill "$pid"
    wait "$pid" 2>/dev/null || true
    echo "$name.png"
}

shot hero 1
shot needs-you needs
shot switcher 1 T1K_DEBUG_OVERLAY=switcher T1K_DEBUG_QUERY=pay
shot overview 1 T1K_DEBUG_OVERLAY=overview
shot outputs outputs
shot setup 1 T1K_DEBUG_OVERLAY=setup-3
# The picker previews the theme the window is in, so the pane and the app match. Catppuccin
# has a dark and a light flavor that both read as clearly not the default.
# Closed tabs in ⌘P: made-up history cards, closed a few hours to days ago.
HIST="$DEMO_HOME/Library/Application Support/t1k/history"
mkdir -p "$HIST"
python3 - "$HIST/cards.jsonl" "$(date +%s)" <<'PY'
import json, sys
path, now = sys.argv[1], int(sys.argv[2])
cards = [
    ("Fix flaky checkout e2e test", "acme-web", "fix/checkout-flake", [(1291, "https://github.com/acme/acme-web/pull/1291")],
     "The Apple Pay sheet raced the cart refresh; the test now waits for the total. PR #1291 merged.", 7200),
    ("Rotate Stripe webhook secret", "payments-api", "chore/rotate-webhook", [],
     "New secret is in Vault and both regions; the old one expires Friday.", 72000),
    ("Bump Terraform AWS provider to 6.x", "infra-terraform", "deps/aws-6", [(88, "https://github.com/acme/infra/pull/88")],
     "Plan is clean on staging; prod needs the S3 ACL change first.", 172800),
    ("Dark mode for the order history screen", "mobile-app", "feat/orders-dark", [],
     "All screens use theme tokens now; screenshots attached to the PR.", 259200),
    ("Explain the refund ledger", "payments-api", "main", [],
     "create_refund() writes the ledger row after Stripe confirms; reversals are separate rows.", 432000),
]
with open(path, "w") as f:
    for i, (title, project, branch, prs, recap, ago) in enumerate(cards):
        f.write(json.dumps({"id": f"demo{i}", "closed_at": now - ago, "title": title, "group": f"/Users/demo/code/{project}",
                            "project": project, "program": "claude", "agent": "claude",
                            "session": f"0000000{i}-0000-0000-0000-000000000000", "branch": branch, "prs": prs,
                            "recap": recap, "output": False}) + "\n")
PY
shot closed 1 T1K_DEBUG_OVERLAY=switcher-closed
shot broadcast 1 T1K_DEBUG_BROADCAST=group,text:"run the tests and fix what fails"
shot usage 1 T1K_DEBUG_USAGE=multi T1K_DEBUG_OVERLAY=usage
PANEL=quick WAIT=6 shot quick-window 1 T1K_DEBUG_QUICK=needs,top
rm "$OUT/quick-window.png"
shot themes 1 T1K_DEBUG_OVERLAY=themes "T1K_THEME=Catppuccin Mocha"
shot themes-light 1 T1K_DEBUG_OVERLAY=themes "T1K_THEME=Catppuccin Latte"
shot hero-light 1 "T1K_THEME=Mercury Light"

# Social sizes: the window scaled onto a dark backdrop with a margin.
fit() { # fit <source> <width> <height> <margin> <out>
    magick -size "$2x$3" gradient:'#1A1C20-#0B0C0E' \
        \( "$OUT/$1.png" -resize "$(($2 - 2 * $4))x$(($3 - 2 * $4))" \) \
        -gravity center -composite "$SOCIAL/$5"
}
n=1
for s in hero needs-you switcher overview outputs; do
    fit "$s" 1270 760 40 "producthunt-$n-$s-1270x760.png"
    n=$((n + 1))
done
fit hero 1200 630 36 "kofi-hero-1200x630.png"
fit hero-light 1200 630 36 "kofi-hero-light-1200x630.png"
# Full bleed, bigger text: the window's top, cut to 1200:630.
magick "$OUT/hero.png" -resize 1200x -gravity north -crop 1200x630+0+0 +repage "$SOCIAL/kofi-hero-crop-1200x630.png"
cp "$OUT/hero.png" "$SOCIAL/slack-hero.png"
echo "done: $OUT"
