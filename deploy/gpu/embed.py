import re, math, sys
import numpy as np
from sentence_transformers import SentenceTransformer
ANSWER = "팥찌"
words, seen = [], set()
for line in open("/root/b5/ko_50k.txt", encoding="utf-8"):
    w = line.split()[0] if line.split() else ""
    if re.fullmatch(r"[가-힣]{2,5}", w) and w not in seen and not re.search(r"(을|를|은|는|에서|요|죠|다|까|며|네|어|아|지만|해|서|면)$", w):
        seen.add(w); words.append(w)
for extra in ["팔찌","붉은실","빨간실","실팔찌","털실","매듭","인연","히나","소녀","맑음","햇빛","날씨","소원","부적","장신구","액세서리","팥","팥죽","팥빙수","목걸이","반지","리본","약속","우정","기억","희생","무지개","우산","홍수","구름"]:
    if extra not in seen: seen.add(extra); words.append(extra)
print(len(words), "words", flush=True)
m = SentenceTransformer("jhgan/ko-sroberta-multitask", device="cuda")
CONCEPT = [ANSWER, "팔찌", "붉은 실 팔찌", "붉은 실", "인연의 붉은 실", "손목에 감는 실"]
E = m.encode(words + CONCEPT, batch_size=512, normalize_embeddings=True, show_progress_bar=False, convert_to_numpy=True)
a, W = E[-len(CONCEPT):].mean(axis=0), E[:-len(CONCEPT)]
a = a / np.linalg.norm(a)
cos = W @ a
order = np.argsort(-cos)
N = len(words)
out = []
for rank, i in enumerate(order, start=1):
    if words[i] == ANSWER: continue
    score = int(round(99 * (1 - math.log(rank) / math.log(N))))
    out.append((words[i], max(score, 0), float(cos[i])))
with open("/root/b5/similarity.tsv", "w", encoding="utf-8") as f:
    for w, s, c in out: f.write(f"{w}\t{s}\n")
print("top:", [(w, s, round(c, 3)) for w, s, c in out[:15]])
print("sample:", [(w, s) for w, s, _ in out[len(out)//2:len(out)//2+3]])
