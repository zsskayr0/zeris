//! `zeris verificar`: integridade do banco e de todos os blobs registrados.

use std::collections::BTreeSet;
use std::fmt;

use crate::blobs::ArmazemBlobs;
use crate::db::Banco;
use crate::erro::Erro;
use crate::snapshot;

#[derive(Debug, Default)]
pub struct Relatorio {
    pub banco_integro: bool,
    pub erro_banco: Option<String>,
    pub blobs_registrados: usize,
    /// Registrados no banco, mas ausentes no disco. **Crítico.**
    pub ausentes: Vec<String>,
    /// Presentes, mas com hash diferente do nome. **Crítico.**
    pub corrompidos: Vec<String>,
    /// No disco, sem registro no banco (upload interrompido): o GC remove depois da carência.
    pub orfaos: Vec<String>,
}

impl Relatorio {
    pub fn ok(&self) -> bool {
        self.banco_integro && self.ausentes.is_empty() && self.corrompidos.is_empty()
    }
}

impl fmt::Display for Relatorio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let marca = |ok: bool| if ok { "OK  " } else { "FALHA" };
        writeln!(
            f,
            "{} banco: {}",
            marca(self.banco_integro),
            self.erro_banco.as_deref().unwrap_or("integrity_check ok")
        )?;
        writeln!(f, "     blobs registrados: {}", self.blobs_registrados)?;
        writeln!(f, "{} blobs ausentes no disco: {}", marca(self.ausentes.is_empty()), self.ausentes.len())?;
        for h in &self.ausentes {
            writeln!(f, "       - {h}")?;
        }
        writeln!(f, "{} blobs corrompidos: {}", marca(self.corrompidos.is_empty()), self.corrompidos.len())?;
        for h in &self.corrompidos {
            writeln!(f, "       - {h}")?;
        }
        write!(f, "     blobs órfãos (sem registro): {}", self.orfaos.len())
    }
}

pub fn verificar(banco: &Banco, blobs: &ArmazemBlobs) -> Result<Relatorio, Erro> {
    let mut rel = Relatorio::default();
    match banco.ler_sync(snapshot::integridade) {
        Ok(()) => rel.banco_integro = true,
        Err(e) => rel.erro_banco = Some(e.to_string()),
    }

    let registrados: BTreeSet<String> = banco.ler_sync(|c| {
        let mut stmt = c.prepare("SELECT sha256 FROM blob")?;
        let v = stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(v)
    })?;
    rel.blobs_registrados = registrados.len();

    for sha in &registrados {
        if !blobs.existe(sha) {
            rel.ausentes.push(sha.clone());
            continue;
        }
        match blobs.verificar(sha) {
            Ok(true) => {}
            Ok(false) | Err(_) => rel.corrompidos.push(sha.clone()),
        }
    }

    let em_disco: BTreeSet<String> = blobs.listar()?.into_iter().collect();
    rel.orfaos = em_disco.difference(&registrados).cloned().collect();
    Ok(rel)
}
