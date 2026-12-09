"""Summary of a race log (race.py or race_fair.py): per file and app, drop the first round, median with min and max.
python tools/race_summary.py out/fair_<date>.txt
A line whose result is not a dict ("no window", "could not start") counts as a failed round, never as a missing one."""
import sys, ast, statistics
from collections import defaultdict

runs = defaultdict(list)
for line in open(sys.argv[1], encoding="utf8"):
    parts = line.strip().split(" ", 2)
    if len(parts) < 3: continue
    try: r = ast.literal_eval(parts[2]) if parts[2].startswith("{") else {"picture": False, "why": parts[2]}
    except (ValueError, SyntaxError): r = {"picture": False, "why": parts[2]}
    runs[(parts[0], parts[1])].append(r)


def fmt(v): return "-" if not v else f"{statistics.median(v):.2f} s ({min(v):.2f} to {max(v):.2f})"


print("| File | App | Rounds counted | Picture recognisable |")
print("|---|---|---|---|")
for (f, app), rs in runs.items():
    rs = rs[1:]  # the first round warms the disk cache
    ok = [r["recognisable"] for r in rs if r.get("picture") and r.get("recognisable") is not None]
    bad = len(rs) - len(ok)
    print(f"| {f} | {app} | {len(ok)} of {len(rs)}{f' ({bad} never showed the picture)' if bad else ''} | {fmt(ok)} |")
