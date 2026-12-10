//! S4-A2: segmentation in Brazilian Portuguese, as 30 snapshot cases covering
//! characters per line, characters per second, minimum and maximum duration
//! and the rule of never breaking after an article, preposition or
//! conjunction.
//!
//! Each case is written as text: words take 60 ms per letter plus 100 ms,
//! with 80 ms between words; `|` is a pause of 900 ms and `#` a cut.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ae_subtitles::segment::{segment, SegmentWord};
use ae_subtitles::template::Segmentation;

const TRADITIONAL: Segmentation = Segmentation::Traditional {
    max_chars_per_line: 42,
    max_lines: 2,
    max_chars_per_second: 17.0,
    min_duration_ms: 1000,
    max_duration_ms: 7000,
};

const DYNAMIC: Segmentation = Segmentation::Dynamic {
    max_words: 3,
    max_chars_per_line: 20,
    min_duration_ms: 400,
    max_duration_ms: 2500,
};

const DYNAMIC_FOUR: Segmentation = Segmentation::Dynamic {
    max_words: 4,
    max_chars_per_line: 24,
    min_duration_ms: 500,
    max_duration_ms: 3000,
};

fn words(script: &str) -> Vec<SegmentWord> {
    words_paced(script, 60, 100)
}

fn words_paced(script: &str, per_letter_ms: i64, base_ms: i64) -> Vec<SegmentWord> {
    let mut at = 0i64;
    let mut out = Vec::new();
    let mut after_cut = false;
    for token in script.split_whitespace() {
        match token {
            "|" => at += 900_000,
            "#" => after_cut = true,
            text => {
                let length = (per_letter_ms * text.chars().count() as i64 + base_ms) * 1000;
                out.push(SegmentWord {
                    text: text.into(),
                    start_us: at,
                    end_us: at + length,
                    after_cut,
                });
                after_cut = false;
                at += length + 80_000;
            }
        }
    }
    out
}

fn show(script: &str, segmentation: &Segmentation) -> String {
    show_words(&words(script), segmentation)
}

fn show_words(words: &[SegmentWord], segmentation: &Segmentation) -> String {
    segment(words, segmentation)
        .iter()
        .map(|segment| {
            let lines: Vec<String> = segment
                .lines
                .iter()
                .map(|line| {
                    words[line.clone()]
                        .iter()
                        .map(|word| word.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect();
            format!(
                "{:>6}-{:>6} ms | {}",
                segment.start_us / 1000,
                segment.end_us / 1000,
                lines.join(" / ")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

macro_rules! case {
    ($name:ident, $script:expr, $segmentation:expr) => {
        #[test]
        fn $name() {
            insta::assert_snapshot!(show($script, &$segmentation));
        }
    };
}

// Traditional: characters per line and lines.
case!(
    t01_short_sentence_on_one_line,
    "Olá, pessoal, tudo bem?",
    TRADITIONAL
);
case!(
    t02_long_sentence_on_two_balanced_lines,
    "Hoje eu vou mostrar como editar um vídeo inteiro sem sair do aplicativo",
    TRADITIONAL
);
case!(
    t03_more_than_two_lines_becomes_two_blocks,
    "Quando a gente começa a gravar vídeos para a internet quase sempre esquece de pensar na legenda e no tempo de leitura de quem assiste sem som",
    TRADITIONAL
);
case!(
    t04_no_line_break_after_de,
    "Esse é o melhor jeito de editar vídeos longos sem perder nada de importante",
    TRADITIONAL
);
case!(
    t05_no_line_break_after_an_article,
    "Ontem a equipe inteira revisou o material e aprovou a versão final do roteiro",
    TRADITIONAL
);
case!(
    t06_no_line_break_after_e,
    "Primeiro você grava tudo com calma e depois corta as pausas mais longas",
    TRADITIONAL
);
case!(
    t07_no_block_ending_on_na,
    "A gravação ficou ótima mas o áudio estava muito baixo então eu refiz tudo na semana seguinte com outro microfone",
    TRADITIONAL
);
case!(
    t08_no_block_ending_on_pelo,
    "Muita gente me pergunta como eu organizo os arquivos depois da gravação e eu respondo sempre pelo mesmo caminho",
    TRADITIONAL
);
case!(
    t09_no_block_ending_on_crase,
    "Depois de exportar o vídeo eu volto para o projeto e confiro cada detalhe antes de enviar à equipe",
    TRADITIONAL
);
case!(
    t10_sentence_end_closes_the_block,
    "Oi. Tudo bem? Vamos começar.",
    TRADITIONAL
);
case!(
    t11_long_pause_closes_the_block,
    "Então | vamos lá",
    TRADITIONAL
);
case!(
    t12_cut_closes_the_block,
    "Isso aqui # ficou muito melhor",
    TRADITIONAL
);
case!(
    t13_short_block_gets_the_minimum_duration,
    "Sim.",
    TRADITIONAL
);
case!(
    t14_minimum_duration_stops_at_the_next_block,
    "Sim. Com certeza, vamos nessa.",
    TRADITIONAL
);
case!(
    t15_comma_after_de_may_end_a_line,
    "Eu gosto muito de, sinceramente, editar vídeos curtos",
    TRADITIONAL
);
case!(
    t16_numbers_and_accents,
    "Em 2026 o vídeo vertical já é o padrão em quase tudo",
    TRADITIONAL
);
case!(
    t17_word_longer_than_a_line_stays_alone,
    "anticonstitucionalissimamente-falando-de-novo-aqui",
    TRADITIONAL
);
case!(t18_nothing_to_segment, "", TRADITIONAL);

#[test]
fn t19_reading_speed_lengthens_the_block() {
    // Spoken fast: 40 characters in about a second need 2.4 s at 17 cps.
    insta::assert_snapshot!(show_words(
        &words_paced("Isso aqui ficou realmente muito bom demais", 15, 10),
        &TRADITIONAL
    ));
}

#[test]
fn t20_maximum_duration_splits_slow_speech() {
    // Spoken slowly: the block reaches 7 s before 84 characters.
    insta::assert_snapshot!(show_words(
        &words_paced(
            "Eu vou falar bem devagar para que todo mundo consiga entender cada palavra",
            120,
            400
        ),
        &TRADITIONAL
    ));
}

// Dynamic: words per block and one line.
case!(
    d21_three_words_per_block,
    "Isso muda tudo para quem grava vídeo todo dia",
    DYNAMIC
);
case!(
    d22_characters_limit_before_three_words,
    "Extraordinariamente impressionante resultado final",
    DYNAMIC
);
case!(
    d23_function_word_goes_with_the_next_word,
    "Eu vou para casa agora mesmo",
    DYNAMIC
);
case!(
    d24_sentence_end_in_dynamic,
    "Pronto. Agora sim ficou bom.",
    DYNAMIC
);
case!(d25_pause_in_dynamic, "Olha | só isso", DYNAMIC);
case!(d26_minimum_duration_in_dynamic, "Oi", DYNAMIC);
case!(
    d27_only_function_words_still_fit,
    "de do da de do da",
    DYNAMIC
);
case!(
    d28_four_words_per_block,
    "Você precisa ver isso agora mesmo comigo aqui",
    DYNAMIC_FOUR
);
case!(
    d29_contraction_numa_stays_with_its_noun,
    "Eu estava numa reunião muito longa ontem",
    DYNAMIC_FOUR
);

#[test]
fn t30_three_lines_when_the_template_allows() {
    let three = Segmentation::Traditional {
        max_chars_per_line: 20,
        max_lines: 3,
        max_chars_per_second: 25.0,
        min_duration_ms: 1000,
        max_duration_ms: 10_000,
    };
    insta::assert_snapshot!(show(
        "Cada linha tem no máximo vinte letras para caber bem",
        &three
    ));
}
