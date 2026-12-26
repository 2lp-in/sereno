//! Tempo em ISO-8601 UTC sem `chrono`: conversão pura entre o texto
//! canônico (`AAAA-MM-DDTHH:MM:SSZ`, fração opcional) e segundos Unix.
//!
//! O store não lê relógio: todo carimbo entra pelo chamador como
//! texto ISO-8601 UTC (convenção das specs) e as comparações com
//! janela (graça de spk, faxina) passam por aqui. As funções são
//! puras e testadas nos dois sentidos.

/// Converte um carimbo ISO-8601 UTC canônico pra segundos Unix.
/// Aceita fração de segundo (ignorada, truncada). Qualquer outra
/// forma devolve `None` — quem chama decide o erro nomeado.
pub fn iso_para_unix(texto: &str) -> Option<i64> {
    let b = texto.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let numero = |faixa: std::ops::Range<usize>| -> Option<i64> {
        let mut n: i64 = 0;
        for &c in &b[faixa] {
            if !c.is_ascii_digit() {
                return None;
            }
            n = n * 10 + i64::from(c - b'0');
        }
        Some(n)
    };
    let ano = numero(0..4)?;
    let mes = numero(5..7)?;
    let dia = numero(8..10)?;
    let hora = numero(11..13)?;
    let minuto = numero(14..16)?;
    let segundo = numero(17..19)?;
    // Depois dos segundos: 'Z' direto ou fração seguida de 'Z'.
    let resto = &texto[19..];
    if resto != "Z" && !(resto.starts_with('.') && resto.ends_with('Z') && resto.len() > 2) {
        return None;
    }
    if !(1..=12).contains(&mes) || !(1..=31).contains(&dia) || hora > 23 || minuto > 59 || segundo > 60 {
        return None;
    }
    let dias = dias_de_civil(ano, mes, dia);
    Some(dias * 86_400 + hora * 3_600 + minuto * 60 + segundo)
}

/// Converte segundos Unix pro carimbo ISO-8601 UTC canônico.
pub fn unix_para_iso(ts: i64) -> String {
    let dias = ts.div_euclid(86_400);
    let resto = ts.rem_euclid(86_400);
    let (ano, mes, dia) = civil_de_dias(dias);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        ano,
        mes,
        dia,
        resto / 3_600,
        (resto % 3_600) / 60,
        resto % 60
    )
}

/// Dias desde a época Unix pra uma data civil (algoritmo de
/// Howard Hinnant, domínio público).
fn dias_de_civil(ano: i64, mes: i64, dia: i64) -> i64 {
    let y = if mes <= 2 { ano - 1 } else { ano };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if mes > 2 { mes - 3 } else { mes + 9 };
    let doy = (153 * mp + 2) / 5 + dia - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Inverso de [`dias_de_civil`].
fn civil_de_dias(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dia = doy - (153 * mp + 2) / 5 + 1;
    let mes = if mp < 10 { mp + 3 } else { mp - 9 };
    (if mes <= 2 { y + 1 } else { y }, mes, dia)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ida_e_volta_nos_marcos_conhecidos() {
        assert_eq!(iso_para_unix("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix_para_iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_para_unix("2026-12-26T17:51:00Z"), Some(1_798_307_460));
        assert_eq!(unix_para_iso(1_798_307_460), "2026-12-26T17:51:00Z");
        // Ano bissexto e virada de mês/ano.
        assert_eq!(unix_para_iso(1_709_164_800), "2024-02-29T00:00:00Z");
        assert_eq!(iso_para_unix("2024-02-29T00:00:00Z"), Some(1_709_164_800));
        assert_eq!(unix_para_iso(1_798_761_599), "2026-12-31T23:59:59Z");
        assert_eq!(unix_para_iso(1_798_761_600), "2027-01-01T00:00:00Z");
    }

    #[test]
    fn fracao_e_aceita_e_formas_erradas_sao_recusadas() {
        assert_eq!(iso_para_unix("2026-12-26T17:51:00.123Z"), Some(1_798_307_460));
        assert_eq!(iso_para_unix("2026-12-26 17:51:00Z"), None);
        assert_eq!(iso_para_unix("2026-12-26T17:51:00"), None);
        assert_eq!(iso_para_unix("2026-13-01T00:00:00Z"), None);
        assert_eq!(iso_para_unix("lixo"), None);
        assert_eq!(iso_para_unix(""), None);
    }
}
