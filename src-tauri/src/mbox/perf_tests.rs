//! Test de performance (ignoré par défaut) : `cargo test --release --lib mbox::perf_tests -- --ignored --nocapture`.
//!
//! Génère un mbox synthétique de 50 000 messages variés dans un dossier temporaire puis mesure
//! le débit splitter + `parse_message`, en séquentiel et en parallèle (rayon, comme l'indexeur).

use std::io::{BufWriter, Write};
use std::time::Instant;

use rayon::prelude::*;

use super::{MboxSplitter, parse_message};

const MESSAGES: usize = 50_000;
const MIN_MB_PER_S: f64 = 50.0;
const BATCH: usize = 2_000;

fn write_synthetic_mbox(path: &std::path::Path) -> std::io::Result<u64> {
    let mut out = BufWriter::with_capacity(1 << 20, std::fs::File::create(path)?);
    let paragraph = "Bonjour à tous, voici le compte rendu de la réunion de ce matin. \
                     Les points abordés : budget, planning, recrutement et communication. \
                     From now on we will meet every Monday at 10am in room B.\n";
    let attachment: String = {
        let raw: Vec<u8> = (0..6_000u32).map(|i| (i * 31 % 251) as u8).collect();
        let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, raw);
        encoded
            .as_bytes()
            .chunks(76)
            .map(|c| String::from_utf8_lossy(c).into_owned() + "\n")
            .collect()
    };
    for i in 0..MESSAGES {
        let day = i % 28 + 1;
        let hour = i % 24;
        write!(
            out,
            "From {i}@xxx Mon Jan {day:02} {hour:02}:00:00 +0000 2024\n\
             X-GM-THRID: {thread}\nX-Gmail-Labels: Inbox,Important,Catégorie: Réseaux sociaux\n\
             From: =?UTF-8?Q?Exp=C3=A9diteur_{i}?= <sender{s}@example.com>\nTo: dest{d}@example.org\n\
             Subject: Message de test numéro {i} — réunion\nDate: Mon, {day:02} Jan 2024 {hour:02}:00:00 +0100\n\
             Message-ID: <msg-{i}@example.com>\nReferences: <msg-{r}@example.com>\nMIME-Version: 1.0\n",
            thread = i / 4,
            s = i % 500,
            d = i % 97,
            r = i.saturating_sub(1),
        )?;
        match i % 4 {
            0 => {
                writeln!(out, "Content-Type: text/plain; charset=utf-8\n")?;
                for _ in 0..12 {
                    out.write_all(paragraph.replace("\nFrom ", "\n>From ").as_bytes())?;
                }
            }
            1 => {
                writeln!(
                    out,
                    "Content-Type: multipart/alternative; boundary=\"alt{i}\"\n"
                )?;
                writeln!(out, "--alt{i}\nContent-Type: text/plain; charset=utf-8\n")?;
                for _ in 0..6 {
                    out.write_all(paragraph.as_bytes())?;
                }
                writeln!(out, "--alt{i}\nContent-Type: text/html; charset=utf-8\n")?;
                for _ in 0..6 {
                    writeln!(out, "<p style=\"color:#333\">{}</p>", paragraph.trim_end())?;
                }
                writeln!(out, "--alt{i}--")?;
            }
            2 => {
                writeln!(out, "Content-Type: text/html; charset=utf-8\n")?;
                writeln!(out, "<html><head><style>p{{margin:0}}</style></head><body>")?;
                for _ in 0..10 {
                    writeln!(out, "<div><p>{}</p></div>", paragraph.trim_end())?;
                }
                writeln!(out, "</body></html>")?;
            }
            _ => {
                writeln!(out, "Content-Type: multipart/mixed; boundary=\"mix{i}\"\n")?;
                writeln!(out, "--mix{i}\nContent-Type: text/plain; charset=utf-8\n")?;
                out.write_all(paragraph.as_bytes())?;
                writeln!(
                    out,
                    "--mix{i}\nContent-Type: application/pdf; name=\"rapport-{i}.pdf\"\n\
                     Content-Disposition: attachment; filename=\"rapport-{i}.pdf\"\n\
                     Content-Transfer-Encoding: base64\n"
                )?;
                out.write_all(attachment.as_bytes())?;
                writeln!(out, "--mix{i}--")?;
            }
        }
        writeln!(out)?;
    }
    out.flush()?;
    Ok(std::fs::metadata(path)?.len())
}

fn mb_per_s(bytes: u64, secs: f64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0) / secs.max(f64::EPSILON)
}

#[test]
#[ignore = "test de performance : lancer avec --release -- --ignored --nocapture"]
fn splitter_and_parser_throughput() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("synthetic.mbox");
    let size = write_synthetic_mbox(&path).expect("génération");

    // Séquentiel : un seul thread, splitter + parse_message.
    let start = Instant::now();
    let mut count = 0usize;
    let mut attachments = 0usize;
    for raw in MboxSplitter::open(&path).expect("open") {
        let parsed = parse_message(&raw.expect("message").bytes);
        attachments += parsed.attachments.len();
        count += 1;
    }
    let sequential = mb_per_s(size, start.elapsed().as_secs_f64());
    assert_eq!(count, MESSAGES);
    assert_eq!(attachments, MESSAGES / 4);

    // Parallèle : splitter séquentiel, analyse par lots avec rayon (pipeline de l'indexeur).
    let start = Instant::now();
    let mut splitter = MboxSplitter::open(&path).expect("open");
    let mut parsed_count = 0usize;
    loop {
        let batch: Vec<_> = splitter
            .by_ref()
            .take(BATCH)
            .map(|m| m.expect("message"))
            .collect();
        if batch.is_empty() {
            break;
        }
        parsed_count += batch
            .par_iter()
            .map(|raw| parse_message(&raw.bytes))
            .filter(|p| p.date.is_some())
            .count();
    }
    let parallel = mb_per_s(size, start.elapsed().as_secs_f64());
    assert_eq!(parsed_count, MESSAGES);

    println!(
        "mbox synthétique : {MESSAGES} messages, {:.1} Mo — séquentiel {sequential:.1} Mo/s, parallèle ({} threads) {parallel:.1} Mo/s",
        size as f64 / (1024.0 * 1024.0),
        rayon::current_num_threads(),
    );
    assert!(
        sequential >= MIN_MB_PER_S,
        "débit séquentiel {sequential:.1} Mo/s < {MIN_MB_PER_S} Mo/s"
    );
    assert!(
        parallel >= MIN_MB_PER_S,
        "débit parallèle {parallel:.1} Mo/s < {MIN_MB_PER_S} Mo/s"
    );
}
