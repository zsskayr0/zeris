//! Listas de domínio da ficha do funcionário (F1, fatia 1b, D29) e o PIS/PASEP.
//!
//! Cada lista guarda um **código estável** (o que vai para o banco e para a API) e um rótulo
//! para a tela. As que vêm de fonte oficial citam a fonte; o que não foi conferido na fonte
//! está marcado como [HIPÓTESE].

use std::fmt;

use serde::{Deserialize, Serialize};

/// Item de lista para a interface: código e rótulo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ItemLista {
    pub codigo: &'static str,
    pub rotulo: &'static str,
}

macro_rules! lista {
    ($(#[$m:meta])* $nome:ident { $($(#[$mv:meta])* $var:ident = $cod:tt : $rot:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
        pub enum $nome {
            $($(#[$mv])* #[serde(rename = $cod)] $var),+
        }

        impl $nome {
            pub const TODOS: &'static [$nome] = &[$($nome::$var),+];

            pub fn codigo(self) -> &'static str {
                match self { $($nome::$var => $cod),+ }
            }

            pub fn rotulo(self) -> &'static str {
                match self { $($nome::$var => $rot),+ }
            }

            pub fn de_codigo(s: &str) -> Option<Self> {
                Self::TODOS.iter().copied().find(|x| x.codigo() == s)
            }

            pub fn itens() -> Vec<ItemLista> {
                Self::TODOS.iter().map(|x| ItemLista { codigo: x.codigo(), rotulo: x.rotulo() }).collect()
            }
        }

        impl fmt::Display for $nome {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.rotulo())
            }
        }
    };
}

lista! {
    /// Grau de instrução do eSocial (`grauInstr`, eventos S-2200/S-2205, leiaute S-1.3).
    /// Os códigos 01 e 08 a 12 foram conferidos em documentação do S-2200; os rótulos de 02 a 07
    /// seguem a tabela do leiaute como lembrada [HIPÓTESE: conferir no MOS vigente].
    Escolaridade {
        Analfabeto = "01": "Analfabeto",
        FundamentalAte5Incompleto = "02": "Até o 5º ano incompleto do ensino fundamental",
        Fundamental5Completo = "03": "5º ano completo do ensino fundamental",
        Fundamental6a9Incompleto = "04": "Do 6º ao 9º ano incompleto do ensino fundamental",
        FundamentalCompleto = "05": "Ensino fundamental completo",
        MedioIncompleto = "06": "Ensino médio incompleto",
        MedioCompleto = "07": "Ensino médio completo",
        SuperiorIncompleto = "08": "Educação superior incompleta",
        SuperiorCompleto = "09": "Educação superior completa",
        PosGraduacao = "10": "Pós-graduação completa",
        Mestrado = "11": "Mestrado completo",
        Doutorado = "12": "Doutorado completo",
    }
}

lista! {
    /// Cor ou raça: as cinco categorias do IBGE, mais "não informado" (o eSocial aceita).
    /// [HIPÓTESE: categorias conferidas de memória, não na publicação do IBGE.]
    /// Dado sensível (LGPD art. 5º, II): classe `sensivel`.
    CorRaca {
        Branca = "branca": "Branca",
        Preta = "preta": "Preta",
        Parda = "parda": "Parda",
        Amarela = "amarela": "Amarela",
        Indigena = "indigena": "Indígena",
        NaoInformado = "nao_informado": "Não informado",
    }
}

lista! {
    /// Categoria da CNH: A a E (CTB, art. 143) e a ACC (resolução do Contran). As combinações
    /// impressas na carteira (AB, AC, AD, AE) [HIPÓTESE] também são aceitas.
    CategoriaCnh {
        Acc = "ACC": "ACC (ciclomotor)",
        A = "A": "A",
        B = "B": "B",
        C = "C": "C",
        D = "D": "D",
        E = "E": "E",
        Ab = "AB": "AB",
        Ac = "AC": "AC",
        Ad = "AD": "AD",
        Ae = "AE": "AE",
    }
}

lista! {
    /// [HIPÓTESE] Lista própria; o eSocial só pede o sexo.
    Genero {
        Feminino = "feminino": "Feminino",
        Masculino = "masculino": "Masculino",
        Outro = "outro": "Outro",
        NaoInformado = "nao_informado": "Prefere não informar",
    }
}

lista! {
    /// Estado civil como no eSocial (`estCiv`). [HIPÓTESE: conferir no leiaute vigente.]
    EstadoCivil {
        Solteiro = "solteiro": "Solteiro(a)",
        Casado = "casado": "Casado(a)",
        Divorciado = "divorciado": "Divorciado(a)",
        Separado = "separado": "Separado(a) judicialmente",
        Viuvo = "viuvo": "Viúvo(a)",
    }
}

lista! {
    /// Unidades da federação.
    Uf {
        Ac = "AC": "Acre", Al = "AL": "Alagoas", Ap = "AP": "Amapá", Am = "AM": "Amazonas",
        Ba = "BA": "Bahia", Ce = "CE": "Ceará", Df = "DF": "Distrito Federal",
        Es = "ES": "Espírito Santo", Go = "GO": "Goiás", Ma = "MA": "Maranhão",
        Mt = "MT": "Mato Grosso", Ms = "MS": "Mato Grosso do Sul", Mg = "MG": "Minas Gerais",
        Pa = "PA": "Pará", Pb = "PB": "Paraíba", Pr = "PR": "Paraná", Pe = "PE": "Pernambuco",
        Pi = "PI": "Piauí", Rj = "RJ": "Rio de Janeiro", Rn = "RN": "Rio Grande do Norte",
        Rs = "RS": "Rio Grande do Sul", Ro = "RO": "Rondônia", Rr = "RR": "Roraima",
        Sc = "SC": "Santa Catarina", Sp = "SP": "São Paulo", Se = "SE": "Sergipe",
        To = "TO": "Tocantins",
    }
}

lista! {
    TipoConta {
        Corrente = "corrente": "Conta corrente",
        Poupanca = "poupanca": "Conta poupança",
        Salario = "salario": "Conta salário",
    }
}

lista! {
    TipoChavePix {
        Cpf = "cpf": "CPF",
        Telefone = "telefone": "Telefone",
        Email = "email": "E-mail",
        Aleatoria = "aleatoria": "Chave aleatória",
    }
}

lista! {
    RelacaoDependente {
        Filho = "filho": "Filho(a)",
        Conjuge = "conjuge": "Cônjuge",
        Outro = "outro": "Outro",
    }
}

lista! {
    /// Só registra o que a casa informa [PENDENTE: regra de contribuição sindical].
    SituacaoContribuicao {
        Autorizada = "autorizada": "Autorizada",
        NaoAutorizada = "nao_autorizada": "Não autorizada",
        NaoInformado = "nao_informado": "Não informado",
    }
}

lista! {
    /// Elegibilidade e valores ficam para a F3 (D18).
    TipoBeneficio {
        Va = "va": "Vale-alimentação",
        Vt = "vt": "Vale-transporte",
        Outro = "outro": "Outro",
    }
}

lista! {
    /// Adicional do vínculo (arquitetura §4, tabela 3), com vigência por tipo. Só registro:
    /// [PENDENTE: o cálculo de cada adicional fica para a F3, verificado com fonte apropriada.]
    TipoAdicional {
        Insalubridade = "insalubridade": "Insalubridade",
        Quinquenio = "quinquenio": "Quinquênio",
        SalarioFamilia = "salario_familia": "Salário-família",
        Adiantamento = "adiantamento": "Elegível a adiantamento",
    }
}

lista! {
    /// Abrangência de um feriado (arquitetura §5).
    AbrangenciaFeriado {
        Nacional = "nacional": "Nacional",
        Estadual = "estadual": "Estadual",
        Municipal = "municipal": "Municipal",
    }
}

lista! {
    /// Tipo de um feriado (D50). Só `Feriado` tem efeito (5x2 não trabalha; plantão tem feriado
    /// trabalhado); `Facultativo` é só registro, mostrado com selo.
    TipoFeriado {
        Feriado = "feriado": "Feriado",
        Facultativo = "facultativo": "Ponto facultativo",
    }
}

lista! {
    /// Efeito de um tipo de ocorrência (arquitetura §6). Fechado no código; imutável depois do
    /// primeiro uso. `ferias` é acréscimo desta fatia.
    EfeitoOcorrencia {
        Ferias = "ferias": "Férias",
        Afastamento = "afastamento": "Afastamento",
        Falta = "falta": "Falta",
        FaltaParcial = "falta_parcial": "Falta parcial",
        Atestado = "atestado": "Atestado",
        Extra = "extra": "Extra",
        ExtraExterno = "extra_externo": "Extra (externo)",
        FeriadoTrabalhado = "feriado_trabalhado": "Feriado trabalhado",
        Troca = "troca": "Troca",
        AvisoPrevio = "aviso_previo": "Aviso prévio",
        Advertencia = "advertencia": "Advertência",
        Suspensao = "suspensao": "Suspensão",
        Anotacao = "anotacao": "Anotação",
    }
}

/// Como os dias afetados (`ocorrencia_dia`) de uma ocorrência são obtidos (F2, fatia 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiasAfetados {
    /// Os dias de trabalho da pessoa no período, pela escala (ou marcados à mão).
    PelaEscala,
    /// Cada dia do período declarado: o extra e o feriado trabalhado são o próprio dia trabalhado.
    CadaDia,
    /// Sem dias: registro de período ou disciplinar.
    Nenhum,
}

impl EfeitoOcorrencia {
    /// [HIPÓTESE] Quais efeitos têm dias afetados. Nada é calculado com eles aqui (F3).
    pub fn dias_afetados(self) -> DiasAfetados {
        use EfeitoOcorrencia as E;
        match self {
            E::Falta | E::FaltaParcial | E::Atestado | E::Suspensao | E::Ferias | E::Afastamento => {
                DiasAfetados::PelaEscala
            }
            E::Extra | E::ExtraExterno | E::FeriadoTrabalhado => DiasAfetados::CadaDia,
            E::Troca | E::AvisoPrevio | E::Advertencia | E::Anotacao => DiasAfetados::Nenhum,
        }
    }

    /// [HIPÓTESE] Só o afastamento pode ficar sem fim ("sem volta"). Nos outros efeitos, o fim
    /// vazio é o próprio dia do início.
    pub fn aceita_periodo_aberto(self) -> bool {
        matches!(self, EfeitoOcorrencia::Afastamento)
    }

    /// Efeitos de extra (pedem a modalidade, D31).
    pub fn e_extra(self) -> bool {
        matches!(self, EfeitoOcorrencia::Extra | EfeitoOcorrencia::ExtraExterno)
    }

    /// Ausências que um extra pode cobrir.
    pub fn e_ausencia(self) -> bool {
        matches!(
            self,
            EfeitoOcorrencia::Falta
                | EfeitoOcorrencia::FaltaParcial
                | EfeitoOcorrencia::Atestado
                | EfeitoOcorrencia::Afastamento
                | EfeitoOcorrencia::Suspensao
                | EfeitoOcorrencia::Ferias
        )
    }
}

lista! {
    /// Tipo de extra (D31).
    ModalidadeExtra {
        InternoHolerite = "interno_holerite": "Interno no contracheque",
        InternoPorFora = "interno_por_fora": "Interno por fora",
        ExternoConhecido = "externo_conhecido": "Externo conhecido",
        ExternoEmergencia = "externo_emergencia": "Externo na emergência",
        Terceirizado = "terceirizado": "Terceirizado",
    }
}

impl ModalidadeExtra {
    /// Feito por funcionário da casa.
    pub fn interno(self) -> bool {
        matches!(self, ModalidadeExtra::InternoHolerite | ModalidadeExtra::InternoPorFora)
    }
}

// ---------------------------------------------------------------------------------------------
// PIS/PASEP/NIT
// ---------------------------------------------------------------------------------------------

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ErroPis {
    #[error("o PIS/PASEP precisa ter 11 dígitos")]
    Tamanho,
    #[error("PIS/PASEP inválido: o dígito verificador não confere")]
    DigitoVerificador,
}

/// PIS/PASEP/NIT válido, guardado como 11 dígitos. Nos testes e no gerador é montado em tempo
/// de execução ([`Pis::de_base`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Pis(String);

const PESOS_PIS: [u32; 10] = [3, 2, 9, 8, 7, 6, 5, 4, 3, 2];

fn dv_pis(base: &[u8]) -> u8 {
    let soma: u32 = base.iter().zip(PESOS_PIS).map(|(d, p)| u32::from(*d) * p).sum();
    let r = 11 - soma % 11;
    if r >= 10 { 0 } else { r as u8 }
}

impl Pis {
    pub fn ler(texto: &str) -> Result<Pis, ErroPis> {
        let mut d = Vec::with_capacity(11);
        for c in texto.chars() {
            match c {
                '0'..='9' => d.push(c as u8 - b'0'),
                '.' | '-' | ' ' => {}
                _ => return Err(ErroPis::Tamanho),
            }
        }
        if d.len() != 11 {
            return Err(ErroPis::Tamanho);
        }
        if d.iter().all(|x| *x == 0) || dv_pis(&d[..10]) != d[10] {
            return Err(ErroPis::DigitoVerificador);
        }
        Ok(Pis(d.iter().map(|x| char::from(b'0' + x)).collect()))
    }

    /// Monta um PIS válido a partir de 10 dígitos-base. `None` com dígito fora da faixa.
    pub fn de_base(base: [u8; 10]) -> Option<Pis> {
        if base.iter().any(|d| *d > 9) || base.iter().all(|d| *d == 0) {
            return None;
        }
        let mut s: String = base.iter().map(|x| char::from(b'0' + x)).collect();
        s.push(char::from(b'0' + dv_pis(&base)));
        Some(Pis(s))
    }

    pub fn digitos(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn listas_ida_e_volta() {
        for e in Escolaridade::TODOS {
            assert_eq!(Escolaridade::de_codigo(e.codigo()), Some(*e));
        }
        assert_eq!(Escolaridade::TODOS.len(), 12);
        assert_eq!(Uf::TODOS.len(), 27);
        assert_eq!(CategoriaCnh::de_codigo("B"), Some(CategoriaCnh::B));
        assert_eq!(CorRaca::de_codigo("verde"), None);
        assert_eq!(Escolaridade::Doutorado.codigo(), "12");
    }

    #[test]
    fn pis_montado_e_lido() {
        let p = Pis::de_base([1, 2, 0, 5, 4, 3, 2, 1, 0, 9]).unwrap();
        assert_eq!(Pis::ler(p.digitos()), Ok(p.clone()));
        let mut errado = p.digitos().to_string();
        let ultimo = errado.pop().unwrap();
        errado.push(if ultimo == '9' { '0' } else { char::from(ultimo as u8 + 1) });
        assert_eq!(Pis::ler(&errado), Err(ErroPis::DigitoVerificador));
        assert_eq!(Pis::ler("123"), Err(ErroPis::Tamanho));
        assert!(Pis::de_base([0; 10]).is_none());
    }
}
