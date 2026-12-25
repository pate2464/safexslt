"""Compare every probed leg and print the platform-split extension set."""

import json
import pathlib

HERE = pathlib.Path(__file__).resolve().parent


def load(name):
    return {int(k): v for k, v in json.load(open(HERE / (name + ".json"))).items()}


legs = {n: load(n) for n in [
    "win-cp932", "win-SHIFT_JIS", "win-ms932",
    "judge-cp932", "judge-ms932", "judge-windows-31j",
    "ours-cp932", "ours-SHIFT_JIS",
]}

print("== leg sizes ==")
for n, d in legs.items():
    print("  {:20} total {} mapped {}".format(n, len(d), sum(1 for v in d.values() if v)))

# 1. The three Linux CP932-family names must agree with each other.
print("\n== Linux cp932 vs ms932 vs windows-31j ==")
a, b, c = legs["judge-cp932"], legs["judge-ms932"], legs["judge-windows-31j"]
d1 = [cp for cp in a if a[cp] != b[cp]]
d2 = [cp for cp in a if a[cp] != c[cp]]
print("  cp932!=ms932:", len(d1), " cp932!=windows-31j:", len(d2))

# 2. Windows ms932: does the Windows oracle transcode it at all?
print("\n== Windows ms932 ==")
w = legs["win-ms932"]
same_as_utf8 = sum(1 for cp, v in w.items() if v is not None)
print("  mapped:", same_as_utf8, "of", len(w))

# 3. Where the two platforms' CP932 charmaps disagree.
print("\n== Windows cp932 vs Linux cp932 ==")
win, lin = legs["win-cp932"], legs["judge-cp932"]
only_win = sorted(cp for cp in win if win[cp] is not None and lin[cp] is None)
only_lin = sorted(cp for cp in win if win[cp] is None and lin[cp] is not None)
both_diff = sorted(cp for cp in win if win[cp] is not None and lin[cp] is not None and win[cp] != lin[cp])
print("  windows-only:", len(only_win), [hex(x) for x in only_win[:20]])
print("  linux-only:", len(only_lin), [hex(x) for x in only_lin[:20]])
print("  both-but-different:", len(both_diff), [(hex(x), win[x], lin[x]) for x in both_diff[:20]])

# 4. Our binary against each platform's judge.
print("\n== ours vs the judges ==")
ours = legs["ours-cp932"]
miss_win = sorted(cp for cp in win if win[cp] is not None and ours[cp] is None)
extra_win = sorted(cp for cp in win if win[cp] is None and ours[cp] is not None)
wrong_win = sorted(cp for cp in win if win[cp] is not None and ours[cp] is not None and win[cp] != ours[cp])
print("  vs Windows: missing", len(miss_win), "extra", len(extra_win), "wrong-bytes", len(wrong_win))
miss_lin = sorted(cp for cp in lin if lin[cp] is not None and ours[cp] is None)
extra_lin = sorted(cp for cp in lin if lin[cp] is None and ours[cp] is not None)
wrong_lin = sorted(cp for cp in lin if lin[cp] is not None and ours[cp] is not None and lin[cp] != ours[cp])
print("  vs Linux:   missing", len(miss_lin), "extra", len(extra_lin), "wrong-bytes", len(wrong_lin))

# 5. Our Shift_JIS base against the judges' Shift_JIS.
print("\n== our SHIFT_JIS vs the judges' ==")
os_ = legs["ours-SHIFT_JIS"]
for name in ["win-SHIFT_JIS"]:
    j = legs[name]
    miss = sorted(cp for cp in j if j[cp] is not None and os_[cp] is None)
    extra = sorted(cp for cp in j if j[cp] is None and os_[cp] is not None)
    wrong = sorted(cp for cp in j if j[cp] is not None and os_[cp] is not None and j[cp] != os_[cp])
    print("  vs {}: missing {} extra {} wrong {}".format(name, len(miss), len(extra), len(wrong)))
    for cp in (miss + extra + wrong)[:20]:
        print("    U+{:04X} judge={} ours={}".format(cp, j[cp], os_[cp]))

# 6. The extension set each platform needs (cp932 minus our Shift_JIS base).
print("\n== extension sets (cp932 map minus OUR sjis base) ==")
for label, j in (("Windows", win), ("Linux", lin)):
    ext = sorted(cp for cp in j if j[cp] is not None and os_[cp] is None)
    clash = sorted(cp for cp in j if j[cp] is not None and os_[cp] is not None and j[cp] != os_[cp])
    print("  {}: {} extensions, {} clashes with the sjis base".format(label, len(ext), len(clash)))
    for cp in clash[:20]:
        print("    CLASH U+{:04X} cp932={} sjis={}".format(cp, j[cp], os_[cp]))