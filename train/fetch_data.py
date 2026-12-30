"""Lichess の評価済み局面データを、先頭から必要な分だけ取得する（続きから再開できる）。

使い方: python train/fetch_data.py --mb 150
途中で止めても、同じコマンドで続きから取る。配布元のファイルが新しくなっていたら、混ざらないように止まる。
"""
import argparse
import json
import time
import urllib.request
from pathlib import Path

URL = "https://database.lichess.org/lichess_db_eval.jsonl.zst"
OUT = Path(__file__).parent / "data/raw/lichess_eval.head.zst"


def request(method="GET", **headers):
    return urllib.request.urlopen(urllib.request.Request(URL, method=method, headers=headers), timeout=60)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--mb", type=int, required=True, help="先頭から何MBまで取るか（1MB=100万バイト）")
    a = ap.parse_args()
    OUT.parent.mkdir(parents=True, exist_ok=True)
    info = OUT.with_suffix(".json")

    with request("HEAD") as r:
        now = {"url": URL, "last_modified": r.headers["Last-Modified"], "total_bytes": int(r.headers["Content-Length"])}
    if info.exists() and (old := json.loads(info.read_text(encoding="utf-8"))) != now:
        raise SystemExit(f"配布元のファイルが変わっています。続きは取れません。\n前回: {old}\n今回: {now}")
    info.write_text(json.dumps(now, indent=2), encoding="utf-8")

    goal = min(a.mb * 1_000_000, now["total_bytes"])
    have = OUT.stat().st_size if OUT.exists() else 0
    print(f"取得済み {have / 1e6:.0f}MB → 目標 {goal / 1e6:.0f}MB（全体 {now['total_bytes'] / 1e9:.1f}GB、{now['last_modified']}）", flush=True)
    tries = 0
    while have < goal:
        began, start = time.time(), have
        try:
            with request(Range=f"bytes={have}-{goal - 1}") as r, open(OUT, "ab") as f:
                if r.status != 206 or r.headers["Last-Modified"] != now["last_modified"]:
                    raise SystemExit("途中からの取得ができませんでした")
                shown = time.time()
                while chunk := r.read(1 << 18):
                    f.write(chunk)
                    have += len(chunk)
                    if time.time() - shown > 20:
                        shown = time.time()
                        speed = (have - start) / (shown - began)
                        print(f"{have / 1e6:.0f}MB  {speed / 1e6:.2f}MB/秒  残り約{(goal - have) / speed / 60:.0f}分", flush=True)
        except OSError as e:
            print(f"切断: {e}", flush=True)
        tries = 0 if have > start else tries + 1
        if tries > 5:
            raise SystemExit("取得を続けられません。時間をおいて、もう一度実行してください。")
        if have < goal:
            time.sleep(5)
    print(f"完了 {have:,}バイト")


if __name__ == "__main__":
    main()
