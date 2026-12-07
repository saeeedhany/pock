import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import engine

HERE = Path(__file__).parent
FIXTURES = HERE.parent.parent / "tests" / "fixtures"

LONG_EN = "By noon the streets are full. A man sells oranges from a cart, children run between the stalls, and an old radio plays songs that everyone seems to know by heart. I sat on the steps of a closed shop and watched the light move across the walls, slowly turning them from grey to gold. Later a woman offered me a cup of coffee and asked where I was from. When I told her, she laughed and said that the whole world passes through this street sooner or later, and that the street does not mind at all."
LONG_AR = [
    "بحلول الظهر تمتلئ الشوارع. ",
    "رجل يبيع البرتقال من عربة، والأطفال يركضون بين الأكشاك، وراديو قديم يذيع أغاني يبدو أن الجميع يحفظونها عن ظهر قلب. ",
    "جلست على درجات متجر مغلق وراقبت الضوء يتحرك على الجدران، فيحوّلها ببطء من الرمادي إلى الذهبي. ",
    "لاحقًا قدّمت لي امرأة فنجان قهوة وسألتني من أين أنا. ",
    "وعندما أخبرتها، ضحكت وقالت إن العالم كله يمر بهذا الشارع عاجلًا أم آجلًا، وإن الشارع لا يمانع ذلك أبدًا.",
]
LONG_BACK = [
    "By noon the streets are full. ",
    "A man sells oranges from a cart, children run between the stalls, and an old radio plays songs that everyone seems to know by heart. ",
    "I sat on the steps of a closed shop and watched the light move on the walls, slowly turning them from gray to gold. ",
    "Later, a woman offered me a cup of coffee and asked me where I was from. ",
    "When I told her, she laughed and said that the whole world passes through this street sooner or later, and that the street does not mind at all.",
]


def plain(src, parts, translit=None):
    sentences = [{"trans": p, "orig": ""} for p in parts]
    if translit:
        sentences.append({"translit": translit})
    return json.dumps({"sentences": sentences, "src": src}, ensure_ascii=False)


REPLIES = [
    ("auto", "ar", "run", (FIXTURES / "google_word_en_ar.json").read_text(encoding="utf-8")),
    ("auto", "en", "كيف حالك اليوم؟", (FIXTURES / "google_ar_en.json").read_text(encoding="utf-8")),
    ("auto", "fr", "كيف حالك اليوم؟", plain("ar", ["Comment vas-tu aujourd'hui ?"])),
    ("auto", "ar", "The market wakes up before the sun does.", plain("en", ["يستيقظ السوق قبل أن تشرق الشمس."])),
    ("auto", "ar", "Nobody here is in a hurry, and somehow everything still gets done on time.", plain("en", ["لا أحد هنا في عجلة من أمره، ومع ذلك يُنجز كل شيء في وقته بطريقة ما."])),
    ("auto", "ar", LONG_EN, plain("en", LONG_AR)),
    ("ar", "en", "".join(LONG_AR), plain("ar", LONG_BACK)),
    ("auto", "ar", "Night light", plain("en", ["الإضاءة الليلية"])),
    ("auto", "ar", "Open every day from nine to five", plain("en", ["مفتوح كل يوم من التاسعة إلى الخامسة"])),
    ("auto", "ar", "Open every day from nine to six", plain("en", ["مفتوح كل يوم من التاسعة إلى السادسة"])),
    ("auto", "en", "مرحبا بكم في مكتبة المدينة", plain("ar", ["Welcome to the city library"])),
    ("auto", "ar", "good morning", plain("en", ["صباح الخير"], "sabah alkhayr")),
    ("auto", "ar", "see you tomorrow", plain("en", ["أراك غدا"], "arak ghadan")),
    ("auto", "ar", "bread", plain("en", ["خبز"], "khubz")),
    ("auto", "ar", "market", plain("en", ["سوق"], "suq")),
    ("auto", "ar", "coffee", plain("en", ["قهوة"], "qahwa")),
    ("auto", "ar", "library", plain("en", ["مكتبة"], "maktaba")),
    ("auto", "en", "شكرا جزيلا", plain("ar", ["Thank you very much"])),
]

if __name__ == "__main__":
    out = HERE / "replies"
    out.mkdir(exist_ok=True)
    index = []
    for sl, tl, q, body in REPLIES:
        key = engine.reply_key(sl, tl, q)
        (out / f"{key}.json").write_text(body, encoding="utf-8")
        index.append(f"{key}\t{sl}\t{tl}\t{q}")
    (out / "index.tsv").write_text("\n".join(index) + "\n", encoding="utf-8")
    print(f"{len(REPLIES)} replies")
