"""swap-email: give a branch's commits CamWight's private GitHub address.

    python -I swap-email.py <repo> <head> [--remote upstream]

Rewrites only commits that are not on the remote's main. In an author or committer line under one of NAMES, any
address but PRIVATE becomes PRIVATE. Names, dates, messages, trees and everyone else's lines stay byte for byte;
a commit above a changed one gets the new parent id. The same old commit always gives the same new one, so
branches that shared commits still do. Nothing is pushed and no branch moves: the old head is kept under
refs/swap-email/<old id>, and the new head is the last line printed. Any failed proof stops it.
"""
import argparse, re, subprocess, sys

NAMES = (b"Cameron Wight", b"CamWight")
PRIVATE = b"91156642+CamWight@users.noreply.github.com"
IDENTITY = re.compile(rb"^(author|committer) (.*) <([^<>]*)> (-?\d+ [+-]\d{4})$")

ap = argparse.ArgumentParser()
ap.add_argument("repo")
ap.add_argument("head")
ap.add_argument("--remote", default="upstream")
a = ap.parse_args()


def git(*args, data=None):
    r = subprocess.run(["git", "-C", a.repo, *args], input=data, capture_output=True)
    if r.returncode:
        sys.exit(f"STOP: git {' '.join(args[:3])}: {r.stderr.decode(errors='replace').strip()}")
    return r.stdout


def text(*args):
    return git(*args).decode().strip()


def split(raw):
    """A commit's header lines and the rest (its message), byte for byte."""
    head, _, message = raw.partition(b"\n\n")
    return head.split(b"\n"), message


def swapped(line):
    m = IDENTITY.match(line)
    if m and m[2] in NAMES and m[3] != PRIVATE:
        return b"%s %s <%s> %s" % (m[1], m[2], PRIVATE, m[4])
    return line


def rewrite(raw, new_of):
    """The commit with its parents and Cam's addresses replaced. A changed commit loses a signature, which no
    longer fits it; an unchanged one is returned as it is."""
    lines, message = split(raw)
    out = []
    for line in lines:
        if line.startswith(b"parent "):
            old = line[7:].decode()
            line = b"parent " + new_of.get(old, old).encode()
        out.append(swapped(line))
    if out == lines:
        return raw, False
    kept, signed, skipping = [], False, False
    for line in out:
        skipping = line.startswith((b"gpgsig ", b"gpgsig-sha256 ")) or (skipping and line.startswith(b" "))
        signed |= skipping
        if not skipping:
            kept.append(line)
    return b"\n".join(kept) + b"\n\n" + message, signed


# The commits not on main: main is fetched first, or commits it has would be rewritten too.
git("fetch", "--quiet", a.remote, "main")
main = text("rev-parse", "FETCH_HEAD")
old_head = text("rev-parse", "--verify", a.head + "^{commit}")
todo = text("rev-list", "--topo-order", "--reverse", old_head, "^" + main).split()
if not todo:
    sys.exit("STOP: every commit is on main already")

new_of, before, unsigned, addresses, others = {}, {}, 0, set(), {}
for old in todo:
    raw = git("cat-file", "commit", old)
    before[old] = raw
    for line in split(raw)[0]:
        m = IDENTITY.match(line)
        if m and m[2] in NAMES and m[3] != PRIVATE:
            addresses.add(m[3])
            if b"\ncommitter GitHub <noreply@github.com>" in raw and re.search(rb"\(#\d+\)$", split(raw)[1].split(b"\n")[0]):
                sys.exit(f"STOP: {old} looks like a commit GitHub landed on main: is the remote's main right?")
        elif m and m[2] not in NAMES:
            others[m[2]] = others.get(m[2], 0) + 1
    new_raw, lost = rewrite(raw, new_of)
    unsigned += lost
    new_of[old] = old if new_raw == raw else git("hash-object", "-t", "commit", "-w", "--stdin", data=new_raw).decode().strip()
new_head = new_of[old_head]

# The proof, read back from the repository.
after = text("rev-list", "--topo-order", "--reverse", new_head, "^" + main).split()
if text("rev-parse", old_head + "^{tree}") != text("rev-parse", new_head + "^{tree}"):
    sys.exit("STOP: the files differ")
# A commit shared with a branch that has landed since is on main under its new id already.
landed = [new for new in new_of.values() if new not in set(after)]
if len(set(new_of.values())) != len(todo) or len(after) + len(landed) != len(todo):
    sys.exit(f"STOP: {len(todo)} commits became {len(after)}, with {len(landed)} on main")
for new in landed:
    git("merge-base", "--is-ancestor", new, main)
for old, new in new_of.items():
    (h1, m1), (h2, m2) = split(before[old]), split(git("cat-file", "commit", new))
    plain = lambda h: [IDENTITY.sub(rb"\1 \2 \4", x) for x in h if x.startswith((b"tree ", b"author ", b"committer ", b"encoding "))]
    parents = lambda h: [x[7:].decode() for x in h if x.startswith(b"parent ")]
    if m1 != m2 or plain(h1) != plain(h2) or [new_of.get(p, p) for p in parents(h1)] != parents(h2):
        sys.exit(f"STOP: {old} changed in more than its address")
    foreign = lambda h: [x for x in h if (m := IDENTITY.match(x)) and m[2] not in NAMES]
    if foreign(h1) != foreign(h2):
        sys.exit(f"STOP: {old} has another person's line changed")
left = sum(any(x in git("cat-file", "commit", new) for x in addresses) for new in after)
if left:
    sys.exit(f"STOP: {left} commits still hold an old address (in a message?)")
diff = git("diff", main + "..." + new_head)
if any(x in diff for x in addresses):
    sys.exit("STOP: a changed file holds an old address")
if addresses:
    git("update-ref", "refs/swap-email/" + old_head, old_head)

changed = sum(o != n for o, n in new_of.items())
print(f"main {main[:10]}, {len(todo)} commits, {changed} rewritten ({len(landed)} of them on main already), {len(addresses)} old address(es) gone, {unsigned} signatures dropped")
print("other people's lines, kept: " + (", ".join(f"{n.decode(errors='replace')} {k}" for n, k in sorted(others.items())) or "none"))
print(f"same files, same count, same names, dates and messages; old head kept as refs/swap-email/{old_head[:10]}...")
print(new_head)