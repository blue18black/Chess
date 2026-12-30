# チェス — 自作AIと対戦

<img src="web/images/app/192.png" width="96" alt="チェス — 自作AIと対戦 のアイコン">

https://blue18black.github.io/Chess/

ブラウザで遊べるチェスの対戦ページです。AIは自作のエンジンで、遊ぶ人の端末の中だけで動きます。サーバーでの計算はありません。

## 遊び方

手番（先手・後手）と強さを選び、「新しい対局」を押します。駒は、押して選んでから行き先を押すか、引っぱって動かします。

盤は3Dで、駒のない所を引っぱると向きが変わります。「視点を戻す」で元の向きに戻ります。「立体の盤」を外すと、平面の盤になります。

| 強さ | AIの中身 |
|---|---|
| 1 入門 | 目先だけを見て、2割ほどは何も考えずに指す |
| 2 初級 | 目先の駒の取り合いだけ見る。判断にむらがある |
| 3 中級 | 浅く読む。たまに緩む |
| 4 上級 | 1手に5万局面を読む |
| 5 最強 | 1手に2秒、全力で読む |

- **待った**：自分が最後に指した手の前まで戻します。AIが考えている途中でも使えます。
- **評価値**：白から見た形勢です。+1.0 がポーン1個分の有利にあたります。
- **読み筋**：お互いに最善を尽くした場合の、AIの予想手順です。
- **棋譜をコピー**：PGN形式でコピーします。ほかのチェスソフトに貼り付けられます。
- 対局は自動で保存され、次に開いたときに続きから遊べます。
- 同じ局面の3回目と50手ルールは、申告なしで引き分けにします。

## ダウンロードして遊ぶ

[公開ページ](https://blue18black.github.io/Chess/)を開き、ブラウザのメニューの「ホーム画面に追加」や「アプリをインストール」で、スマホやパソコンに入れられます。中身はブラウザ版と同じで、全画面で開きます。電波があるときに一度開いておくと、電波がないときも遊べます。

ブラウザのまま遊ぶときも、スマホでは画面を押すと全画面になります（iPhone の Safari は対応していないことがあります。ホーム画面に追加してください）。

## 仕組み

- [engine/](engine/)：Rust製のエンジン。合法手生成、探索、評価をすべて自作しています。同じコードから、パソコン用のUCIエンジンとブラウザ用のWASMを作ります。
  - 探索：反復深化、アルファベータ（PVS）、静止探索、置換表、手の並べ替え、時間管理
  - 評価：自分で学習したニューラルネットワーク（NNUE方式）。1手ごとに変わった駒の分だけ計算し直すので、速く動きます
- [train/](train/)：学習データの作成、学習、検査（Python、PyTorch）
- [web/](web/)：対戦ページ。WASMをWeb Workerで動かすので、AIが考えている間も画面は止まりません。3Dの表示には [three.js](https://threejs.org/)（MITライセンス）を使い、駒の形と絵は自作です。
- [tests/](tests/)：python-chessとの照合と、自動対局によるElo差の測定

### ニューラルネットワーク

駒の配置を768個の入力（駒12種×64マス）で表し、手番側と相手側の2つの視点でそれぞれ256個の値にまとめ、最後に1つの点数にします。重みは整数にして約400KBで、エンジンに組み込んであります（[engine/nets/](engine/nets/)、学習の設定と記録つき）。

### 学習データの出どころ

[Lichessの評価済み局面](https://database.lichess.org/#evals)（CC0）の一部、約86万局面を使っています。付いている点数は、Lichessの利用者のブラウザで **Stockfish が計算したもの**です。つまりこのAIは、Stockfishの形勢判断を手本に学んでいます。Stockfishのコードや重みは使っていません。

学習の前に、次の局面を除いています：チェック中、詰みが見えている、最善手が駒取りか昇格、駒の損得と点数が大きく（3点より多く）違う。最後のものは、隠れた戦術で決まっている局面です。これを除くかどうかで、対局の強さが大きく変わりました。

## 強さの測定

自動対局の結果です。ほかのソフトや人間と比べた強さは、まだ測っていません。

### 改良の記録

| 版 | 相手 | 条件 | 勝-敗-分 | Elo差（95%区間） |
|---|---|---|---|---|
| NNUE評価 | 手作りの評価 | 1秒＋1手0.01秒 | 232-102-66 | +117（+89〜+147） |

### 強さの段階

| 対局 | 局数 | 勝-敗-分 |
|---|---|---|
| 強さ1 対 ランダムに指す相手 | 40 | 40-0-0 |
| 強さ2 対 強さ1 | 40 | 38-0-2 |
| 強さ3 対 強さ2 | 40 | 37-0-3 |
| 強さ4 対 強さ3 | 40 | 36-2-2 |
| 強さ5（1手0.1秒に短縮）対 強さ4 | 40 | 37-1-2 |

パソコン用のエンジンで測りました。同じ開始局面を先後入れ替えて2局ずつ指しています。強さ5は、端末が速いほど深く読めるので強くなります。

## 開発

必要なもの：Rust（`wasm32-unknown-unknown` ターゲットを含む）、Python 3

```
# エンジンのビルドとテスト
cd engine
cargo build --release
cargo test

# 以下はリポジトリの一番上で実行
# ブラウザ用のエンジンを作り直す（web/engine.wasm）
python engine/build_web.py

# 手元で開く → http://localhost:8000/
python -m http.server 8000 -d web

# python-chess との照合と、自動対局
python -m venv train/.venv
train/.venv/Scripts/pip install -r train/requirements.txt --extra-index-url https://download.pytorch.org/whl/cu128
train/.venv/Scripts/python tests/crosscheck_movegen.py
train/.venv/Scripts/python tests/match.py --help
train/.venv/Scripts/python -m pytest tests

# 学習：データの取得（約150MB）→ 作成 → 検査 → 学習 → 検査
train/.venv/Scripts/python train/fetch_data.py --mb 150
train/.venv/Scripts/python train/make_data.py --positions 860000
train/.venv/Scripts/python train/check_data.py train/data/sets/860k
train/.venv/Scripts/python train/train.py --name main
train/.venv/Scripts/python train/check_net.py train/runs/main
# できた train/runs/main/net.nnue を engine/nets/main.nnue に置いてビルドすると組み込まれる
```

パソコン用のエンジンは、AVX2に対応したCPU（おおむね2013年以降）が必要です。

`main` ブランチにプッシュすると、GitHub Actionsが `web/` をGitHub Pagesに公開します。
