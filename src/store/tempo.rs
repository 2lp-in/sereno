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
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
    {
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
    if !(1..=12).contains(&mes)
        || !(1..=31).contains(&dia)
        || hora > 23
        || minuto > 59
        || segundo > 60
    {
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
        assert_eq!(
            iso_para_unix("2026-12-26T17:51:00.123Z"),
            Some(1_798_307_460)
        );
        assert_eq!(iso_para_unix("2026-12-26 17:51:00Z"), None);
        assert_eq!(iso_para_unix("2026-12-26T17:51:00"), None);
        assert_eq!(iso_para_unix("2026-13-01T00:00:00Z"), None);
        assert_eq!(iso_para_unix("lixo"), None);
        assert_eq!(iso_para_unix(""), None);
    }

    /// Cada separador conferido isoladamente: um só errado já
    /// recusa, com todos os outros certos (mutação ph7: os `||` da
    /// checagem de forma virando `&&`).
    #[test]
    fn cada_separador_errado_sozinho_recusa() {
        assert_eq!(iso_para_unix("2026/12-26T17:51:00Z"), None); // [4]
        assert_eq!(iso_para_unix("2026-12/26T17:51:00Z"), None); // [7]
        assert_eq!(iso_para_unix("2026-12-26X17:51:00Z"), None); // [10]
        assert_eq!(iso_para_unix("2026-12-26T17.51:00Z"), None); // [13]
        assert_eq!(iso_para_unix("2026-12-26T17:51.00Z"), None); // [16]
        // Curto demais, com os separadores certos onde alcança.
        assert_eq!(iso_para_unix("2026-12-26T17:51:"), None);
        assert_eq!(iso_para_unix("2026-12-26T17:51:0"), None);
        // Dígito faltando no meio vira não-dígito no campo.
        assert_eq!(iso_para_unix("2026-1-26T17:51:00Z"), None);
    }

    /// O sufixo depois dos segundos: `Z`, ou fração **não vazia**
    /// seguida de `Z` — as três condições, uma de cada vez
    /// (mutação ph7: os `&&` do sufixo e o `>` do comprimento).
    #[test]
    fn sufixo_so_z_ou_fracao_com_z() {
        assert_eq!(iso_para_unix("2026-12-26T17:51:00.Z"), None); // fração vazia
        assert_eq!(iso_para_unix("2026-12-26T17:51:00.123X"), None); // não termina em Z
        assert_eq!(iso_para_unix("2026-12-26T17:51:00X123Z"), None); // não começa com '.'
        assert_eq!(iso_para_unix("2026-12-26T17:51:00ZZ"), None);
        assert_eq!(iso_para_unix("2026-12-26T17:51:00.5Z"), Some(1_798_307_460));
    }

    /// Validação campo a campo: cada campo fora da faixa sozinho
    /// recusa; cada valor de fronteira válido é aceito — inclusive
    /// o segundo 60 (segundo bissexto), que a faixa admite
    /// (mutação ph7: `||`→`&&` e `>`→`>=` nas faixas).
    #[test]
    fn faixas_campo_a_campo_e_fronteiras() {
        assert_eq!(iso_para_unix("2026-00-10T00:00:00Z"), None);
        assert_eq!(iso_para_unix("2026-01-00T00:00:00Z"), None);
        assert_eq!(iso_para_unix("2026-01-32T00:00:00Z"), None);
        assert_eq!(iso_para_unix("2026-01-10T24:00:00Z"), None);
        assert_eq!(iso_para_unix("2026-01-10T00:60:00Z"), None);
        assert_eq!(iso_para_unix("2026-01-10T00:00:61Z"), None);
        // Fronteiras válidas: mês 12, dia 31, 23:59 e o segundo 60.
        assert_eq!(iso_para_unix("2026-12-31T23:59:59Z"), Some(1_798_761_599));
        assert_eq!(iso_para_unix("2026-01-31T23:59:60Z"), Some(1_769_904_000));
        // Hora, minuto e segundo todos não-zero ao mesmo tempo.
        assert_eq!(iso_para_unix("2026-12-26T17:51:42Z"), Some(1_798_307_502));
    }

    /// Marcos absolutos nas bordas do algoritmo civil: era
    /// negativa (ano 0), séculos não bissextos (1900, 2100),
    /// século bissexto (2000), antes e depois da época
    /// (mutação ph7: os termos de era/século de Hinnant).
    #[test]
    fn marcos_absolutos_nas_eras_e_seculos() {
        assert_eq!(iso_para_unix("0000-01-01T00:00:00Z"), Some(-62_167_219_200));
        assert_eq!(unix_para_iso(-62_167_219_200), "0000-01-01T00:00:00Z");
        assert_eq!(iso_para_unix("0001-01-01T00:00:00Z"), Some(-62_135_596_800));
        assert_eq!(iso_para_unix("1969-12-31T23:59:59Z"), Some(-1));
        assert_eq!(unix_para_iso(-1), "1969-12-31T23:59:59Z");
        // 1900 não é bissexto: 28/02 23:59:59 + 1s = 01/03.
        assert_eq!(iso_para_unix("1900-02-28T23:59:59Z"), Some(-2_203_891_201));
        assert_eq!(iso_para_unix("1900-03-01T00:00:00Z"), Some(-2_203_891_200));
        // 2000 é bissexto: o dia a mais é 29/02.
        assert_eq!(iso_para_unix("2000-02-28T23:59:59Z"), Some(951_782_399));
        assert_eq!(iso_para_unix("2000-02-29T00:00:00Z"), Some(951_782_400));
        assert_eq!(unix_para_iso(951_782_400), "2000-02-29T00:00:00Z");
        // 2100 não é bissexto.
        assert_eq!(iso_para_unix("2100-03-01T00:00:00Z"), Some(4_107_542_400));
        assert_eq!(unix_para_iso(4_107_542_400), "2100-03-01T00:00:00Z");
        assert_eq!(iso_para_unix("9999-12-31T23:59:59Z"), Some(253_402_300_799));
        assert_eq!(unix_para_iso(253_402_300_799), "9999-12-31T23:59:59Z");
    }

    /// Varredura de ida e volta sobre uma faixa larga de dias —
    /// qualquer termo errado no algoritmo civil aparece em algum
    /// ponto da grade (mutação ph7: aritmética de Hinnant).
    #[test]
    fn varredura_ida_e_volta() {
        let conferir = |dias: i64| {
            let ts = dias * 86_400 + 45_296; // 12:34:56 do dia
            let texto = unix_para_iso(ts);
            assert_eq!(iso_para_unix(&texto), Some(ts), "dia {dias} ({texto})");
        };
        // A faixa vai do ano 0 ao ano ~4160: é o domínio do
        // formato de 4 dígitos que o parser aceita.
        for dias in (-719_000..=800_000).step_by(997) {
            conferir(dias);
        }
        for dias in -366..=366 {
            conferir(dias);
        }
        // Fronteiras internas do algoritmo: época, ciclo de 400
        // anos (146097 dias) e a troca de era negativa.
        for dias in [
            0, -1, 1, 146_097, -146_097, 146_096, -146_096, -719_528, 719_528,
        ] {
            conferir(dias);
        }
    }
}
