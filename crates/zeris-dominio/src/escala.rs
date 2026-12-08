//! Escala 12x36 e expediente 5x2 (arquitetura §5). Puro: o instante e os feriados vêm de fora.
//!
//! - **Quem trabalha no dia D (12x36):** a equipe cuja âncora vigente em D tem a mesma
//!   paridade de D, isto é, `(D − âncora) mod 2 = 0`. A âncora é um dia de plantão da equipe.
//! - **Noturno:** o plantão pertence ao **dia de início**. Às 02:00 está em curso o plantão
//!   que começou às 19:00 da véspera, com a paridade da véspera.
//! - **Expediente 5x2:** dias úteis (segunda a sexta) menos feriados.

use serde::{Deserialize, Serialize};
use time::macros::format_description;
use time::{Date, PrimitiveDateTime, Time, Weekday};

/// A equipe com esta âncora trabalha no dia `dia`?
pub fn trabalha_no_dia(dia: Date, ancora: Date) -> bool {
    (dia - ancora).whole_days().rem_euclid(2) == 0
}

/// Paridade do dia do mês, como a casa chama o plantão ("PL4N, dias pares"). Só para mostrar:
/// quem trabalha sai da âncora. Em meses de 31 dias, a paridade do calendário inverte na virada
/// (dia 31 e dia 1 são ímpares), e a da âncora não.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ParidadeDia {
    Par,
    Impar,
}

impl ParidadeDia {
    pub fn do_dia(d: Date) -> Self {
        if d.day().is_multiple_of(2) { ParidadeDia::Par } else { ParidadeDia::Impar }
    }
}

/// Horário de um plantão. Se o fim não passa do início, o plantão termina no dia seguinte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Horario {
    pub inicio: Time,
    pub fim: Time,
}

fn ler_hora(s: &str) -> Option<Time> {
    Time::parse(s.trim(), format_description!("[hour]:[minute]")).ok()
}

impl Horario {
    /// `HH:MM` e `HH:MM`.
    pub fn ler(inicio: &str, fim: &str) -> Option<Self> {
        Some(Self { inicio: ler_hora(inicio)?, fim: ler_hora(fim)? })
    }

    pub fn atravessa_meia_noite(self) -> bool {
        self.fim <= self.inicio
    }

    /// `[início, fim)` do plantão que começa em `dia`, em hora local.
    pub fn intervalo(self, dia: Date) -> (PrimitiveDateTime, PrimitiveDateTime) {
        let inicio = PrimitiveDateTime::new(dia, self.inicio);
        let dia_fim = if self.atravessa_meia_noite() { dia.next_day().unwrap_or(dia) } else { dia };
        (inicio, PrimitiveDateTime::new(dia_fim, self.fim))
    }

    /// O plantão que começa em `dia` está em curso no instante?
    pub fn em_curso(self, dia: Date, instante: PrimitiveDateTime) -> bool {
        let (i, f) = self.intervalo(dia);
        i <= instante && instante < f
    }
}

/// Dia útil do expediente 5x2: segunda a sexta, fora dos feriados informados.
pub fn dia_util(dia: Date, feriados: &[Date]) -> bool {
    !matches!(dia.weekday(), Weekday::Saturday | Weekday::Sunday) && !feriados.contains(&dia)
}

/// Instante local `YYYY-MM-DDTHH:MM` (fuso da instituição, sem deslocamento no texto).
pub fn ler_instante(s: &str) -> Option<PrimitiveDateTime> {
    PrimitiveDateTime::parse(s.trim(), format_description!("[year]-[month]-[day]T[hour]:[minute]")).ok()
}

pub fn formatar_instante(t: PrimitiveDateTime) -> String {
    t.format(format_description!("[year]-[month]-[day]T[hour]:[minute]")).expect("formato fixo")
}

#[cfg(test)]
mod testes {
    use time::macros::{date, datetime};

    use super::*;

    const DIURNO: Horario = Horario { inicio: time::macros::time!(07:00), fim: time::macros::time!(19:00) };
    const NOTURNO: Horario = Horario { inicio: time::macros::time!(19:00), fim: time::macros::time!(07:00) };

    #[test]
    fn paridade_pela_ancora_inclusive_antes_dela_e_na_virada_do_mes() {
        let ancora = date!(2026 - 12 - 01);
        for (dia, trabalha) in [
            (date!(2026 - 12 - 01), true),
            (date!(2026 - 12 - 02), false),
            (date!(2026 - 12 - 31), true),
            // Virada de mês de 31 dias: 31/12 e 01/01 são ímpares no calendário, mas a equipe
            // trabalha dia sim, dia não.
            (date!(2027 - 01 - 01), false),
            (date!(2027 - 01 - 02), true),
            // Antes da âncora também vale (mod sempre positivo).
            (date!(2026 - 11 - 30), false),
            (date!(2026 - 11 - 29), true),
        ] {
            assert_eq!(trabalha_no_dia(dia, ancora), trabalha, "{dia}");
        }
        assert_eq!(ParidadeDia::do_dia(date!(2026 - 12 - 31)), ParidadeDia::Impar);
        assert_eq!(ParidadeDia::do_dia(date!(2027 - 01 - 01)), ParidadeDia::Impar);
        assert_eq!(ParidadeDia::do_dia(date!(2027 - 01 - 02)), ParidadeDia::Par);
    }

    #[test]
    fn noturno_pertence_ao_dia_de_inicio() {
        assert!(NOTURNO.atravessa_meia_noite() && !DIURNO.atravessa_meia_noite());
        let vespera = date!(2026 - 12 - 07);
        let dia = date!(2026 - 12 - 08);
        for (instante, de_vespera, do_dia) in [
            (datetime!(2026-12-08 02:00), true, false),
            (datetime!(2026-12-08 00:00), true, false),
            (datetime!(2026-12-07 23:59), true, false),
            (datetime!(2026-12-07 18:59), false, false),
            // 07:00 já é do diurno; o noturno é `[19:00, 07:00)`.
            (datetime!(2026-12-08 06:59), true, false),
            (datetime!(2026-12-08 07:00), false, false),
            (datetime!(2026-12-08 19:00), false, true),
        ] {
            assert_eq!(NOTURNO.em_curso(vespera, instante), de_vespera, "véspera {instante}");
            assert_eq!(NOTURNO.em_curso(dia, instante), do_dia, "dia {instante}");
        }
        assert!(DIURNO.em_curso(dia, datetime!(2026-12-08 07:00)));
        assert!(!DIURNO.em_curso(dia, datetime!(2026-12-08 19:00)));
        assert_eq!(NOTURNO.intervalo(date!(2026 - 12 - 31)).1, datetime!(2027-01-01 07:00));
    }

    #[test]
    fn dia_util_tira_fim_de_semana_e_feriado() {
        let feriados = [date!(2026 - 12 - 25)];
        assert!(dia_util(date!(2026 - 12 - 24), &feriados));
        assert!(!dia_util(date!(2026 - 12 - 25), &feriados), "feriado numa sexta");
        assert!(!dia_util(date!(2026 - 12 - 26), &feriados), "sábado");
        assert!(!dia_util(date!(2026 - 12 - 27), &feriados), "domingo");
    }

    #[test]
    fn instante_local_ida_e_volta() {
        let t = ler_instante("2026-12-08T02:00").unwrap();
        assert_eq!(formatar_instante(t), "2026-12-08T02:00");
        assert!(ler_instante("2026-12-08 02:00").is_none());
        assert_eq!(Horario::ler("07:00", "19:00"), Some(DIURNO));
        assert!(Horario::ler("25:00", "07:00").is_none());
    }
}
