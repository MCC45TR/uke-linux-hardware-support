//! Bounded n-gram backoff. Only the current editor's paragraph is sampled.
//! No learned profile, background training, persistence or network access.
use crate::suggestions::{display_word, lowercase};

// Ordered seed continuations for short messages and cold starts. These also
// keep one-letter completions useful before an alphabetical dictionary lookup.
fn seeds(lang: &str, left: &str, last: &str) -> [&'static str; 3] {
    match lang {
        "tr" => [
            match (left, last) {
                ("çok", "teşekkür") => "ederim ederiz ediyorum ettim",
                ("ne", "zaman") => "geliyorsun geleceksin gelecek müsaitsin başlıyor",
                ("bir", "şey") => "soracağım söylemek daha var değil",
                ("iyi", "ki") => "varsın geldin doğdun",
                ("en", "kısa") => "zamanda sürede",
                ("ben", "de") => "seni iyiyim geliyorum çok öyle",
                ("şu", "an") => "evde işte müsait değilim",
                _ => "",
            },
            match last {
                "merhaba" | "selam" => "nasılsın arkadaşlar herkese bugün ben iyi nasılsınız",
                "günaydın" => "nasılsın bugün herkese iyi arkadaşlar",
                "nasılsın" | "nasılsınız" => "iyi bugün neler ben nasıl",
                "iyiyim" => "teşekkür ederim sen ben de sağ",
                "iyi" => "günler akşamlar geceler sabahlar ki bir olur misin çalışmalar",
                "teşekkür" => "ederim ederiz ediyorum etti etmek",
                "teşekkürler" => "çok iyi ben size",
                "rica" => "ederim ederiz etsem ediyorum",
                "görüşürüz" => "yarın sonra iyi kendine",
                "kendine" => "iyi dikkat",
                "kolay" => "gelsin bir olsun",
                "hoş" => "geldin geldiniz bulduk",
                "geçmiş" => "olsun zaman",
                "mutlu" => "yıllar olsun bir oldum",
                "ben" => "de seni bugün şimdi çok bir biraz daha",
                "sen" => "de nasılsın ne nasıl bugün iyi",
                "seni" => "seviyorum çok özledim arayacağım görmek",
                "çok" => "güzel iyi teşekkür seviyorum güzelmiş uzun fazla mutluyum",
                "bir" => "şey daha gün süre dakika kaç tane yer şekilde",
                "bu" => "gün akşam hafta sabah konuda çok bir kadar yüzden",
                "bugün" | "yarın" => "ne saat hava için sabah çok akşam görüşürüz",
                "hava" => "çok nasıl güzel durumu sıcak soğuk",
                "ne" => "zaman yapıyorsun kadar var oldu güzel demek olsun",
                "nasıl" => "bir gidiyor oldu yapılır olur olacak",
                "şu" => "an anda şekilde kadar konuda",
                "şimdi" => "ne geliyorum bir daha çok",
                "eve" => "geldim gidiyorum geliyorum döndüm ne",
                "saat" => "kaç kaçta sonra önce içinde",
                "daha" => "iyi sonra fazla önce güzel çok",
                "en" => "iyi güzel kısa son çok önemli",
                "tamam" => "teşekkürler o ben görüşürüz şimdi çok",
                "güzel" => "bir oldu olmuş gün",
                "bunu" => "da nasıl yapmak için bana",
                "yeni" => "bir yıl sürüm gün",
                "bana" => "da bir haber yardım göre",
                "yardım" => "eder misin etmek için edebilir",
                "haber" => "ver verir bekliyorum",
                "iyiymiş" | "evet" | "hayır" => "ben bu çok şimdi ama",
                "için" => "de bir çok teşekkür ne",
                "" => "merhaba ben bugün iyi selam nasılsın şimdi bu çok tamam teşekkürler yarın",
                _ => "",
            },
            "bir ve bu için de çok ben ne daha iyi bugün şimdi ama nasıl var sen merhaba tamam evet hayır güzel teşekkür ederim yeni bana sonra zaman ile olarak gibi kadar sadece o da değil en her şey bütün yapmak olacak bence doğru sana bize kolay gerçekten hemen yarın akşam görüşürüz klavye merhabalar merhamet merak teşekkürler nasılsın arkadaşlar arkadaşım burada beraber biliyorum biliyor değilim eğer çünkü dün sabah biraz belki yapıyorum nasılsınız nerede neredesin senin oldu gidiyor beni onları önce ilk iki birkaç hayat herkes telefon ekran mesaj yazıyorum tamamdır",
        ],
        "en" => [
            match (left, last) {
                ("how", "are") => "you things we",
                ("thank", "you") => "so very for again",
                ("i", "will") => "be send call let see",
                ("let", "me") => "know see check try",
                ("see", "you") => "soon later tomorrow there",
                ("a", "lot") => "of more",
                _ => "",
            },
            match last {
                "hello" => "world there how everyone good my",
                "hi" | "hey" => "there how everyone good",
                "good" => "morning night evening afternoon idea luck to",
                "how" => "are is do can much long many was",
                "thank" => "you",
                "thanks" => "for so again a very",
                "i" => "am will have think want would can was need",
                "you" => "are can have will want know for too",
                "are" => "you we going there the they",
                "can" => "you I we be do",
                "what" => "is are do about time would",
                "see" => "you the if how",
                "have" => "a to been the you",
                "this" => "is morning week time will one",
                "it" => "is was will can looks",
                "the" => "same first other next best last new time",
                "a" => "lot few good new great little",
                "on" => "the my a your it",
                "to" => "the be see do get make you",
                "for" => "the your a me you this",
                "let" => "me us",
                "please" => "let send check call help",
                "happy" => "birthday new to with",
                "love" => "you it this the",
                "very" => "much good well nice",
                "sounds" => "good great like",
                "" => "hello I good hi thanks how what can we this please see",
                _ => "",
            },
            "the I to and you a is it in that for this we are on of with can be have will my what how good hello thanks yes no today tomorrow see please would like there your do from at when just about if now more make again keyboard morning evening night day help time people should could great first very love going wait where think want happy sorry sure work friend doing fine right back everyone best welcome",
        ],
        _ => ["", "", ""],
    }
}

pub(super) fn predict(locale: &str, history: &str, prefix: &str, limit: usize) -> Vec<String> {
    let lang = locale.split('_').next().unwrap_or_default();
    let turkish = lang == "tr";
    let start = history.trim_end();
    let sentence = start.is_empty() || start.ends_with(['.', '!', '?']);
    let shift = if prefix.is_empty() { sentence } else { prefix.starts_with(char::is_uppercase) };
    let caps = shift && prefix.chars().nth(1).is_some() && prefix.chars().all(char::is_uppercase);
    let folded = lowercase(prefix, turkish);
    let mut out = Vec::with_capacity(limit);
    let mut add = |candidate: &str| {
        if candidate.len() <= 64 && candidate.chars().all(char::is_alphabetic)
            && (folded.is_empty() || candidate.starts_with(&folded) || candidate == "I" && folded == "i")
        {
            let word = display_word(candidate, turkish, shift, caps);
            if word != prefix && !out.contains(&word) {
                out.push(word);
            }
        }
        out.len() == limit
    };
    // Most recent prefix matches win within each order. Retain punctuation
    // as boundaries rather than joining unrelated sentences.
    let context = lowercase(history, turkish);
    let mut tokens = context.split_whitespace().rev().take(64);
    let last = tokens.next().unwrap_or("");
    let left = tokens.next().unwrap_or("");
    let seed = seeds(lang, left, last);
    if !last.is_empty() && !sentence {
        for depth in [2, 1] {
            let mut previous = None;
            let mut older = None;
            for token in context.split_whitespace().rev().take(64) {
                if let (Some(next), Some(prior)) = (older, previous)
                    && prior == last && (depth == 1 || token == left && !left.is_empty())
                    && add(next)
                {
                    return out;
                }
                older = previous;
                previous = Some(token);
            }
            if depth == 1 && previous == Some(last) && older.is_some_and(&mut add) {
                return out;
            }
            if seed[2 - depth].split_whitespace().any(&mut add) {
                return out;
            }
        }
    } else if seeds(lang, "", "")[1].split_whitespace().any(&mut add) {
        return out;
    }
    seed[2].split_whitespace().any(&mut add);
    out
}

#[test]
fn next_word_backs_off_to_recent_context_and_local_seeds() {
    assert_eq!(predict("tr_TR@f", "Merhaba ", "", 6)[0], "nasılsın");
    assert_eq!(predict("tr_TR", "Çok teşekkür ", "", 5)[0], "ederim");
    assert_eq!(predict("en_US", "how are ", "", 4)[0], "you");
    assert_eq!(predict("en_US", "we build bridges we build ", "", 3)[0], "bridges");
    assert_eq!(predict("tr_TR", "iyi ", "g", 3)[0], "günler");
    assert_eq!(predict("tr_TR", "", "", 9).len(), 9);
    assert!(predict("tr_TR", "Merhaba ", "", 6).iter().all(|s| s != "bridges"));
}
