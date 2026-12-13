// Perfil › Ocorrências (F2, fatia 1): a mesma grade, filtrada pela pessoa; a linha de entrada já vem com ela. No
// celular, a lista em cartões. Sem valores de VA/VT/folha.
import { useSearch } from "@tanstack/react-router";
import { useState } from "react";
import type { PerfilCompleto } from "@/api/ficha";
import type { PessoaSugerida } from "@/api/ocorrencias";
import { hoje } from "@/lib/datas";
import { ListaCelular, useCelular } from "@/telas/ocorrencias/Celular";
import { SeletorCompetencia } from "@/telas/ocorrencias/Competencia";
import { rotuloCompetencia } from "@/telas/ocorrencias/entrada";
import { Grade } from "@/telas/ocorrencias/Grade";

/** A pessoa do perfil no formato de sugestão da grade (vínculo aberto; senão, o mais recente). */
function comoSugestao(p: PerfilCompleto): PessoaSugerida | null {
  const v = p.vinculos.find((x) => x.encerramento == null && !x.encerramento_desconhecido) ?? p.vinculos[0];
  if (!v) return null;
  const escala = v.escala.find((l) => l.fim == null) ?? v.escala.at(-1);
  return {
    pessoa_id: p.id,
    vinculo_id: v.id,
    nome: p.nome,
    apelido: p.apelido ?? null,
    matricula: p.matricula ?? null,
    tipo_vinculo: v.tipo,
    equipe_codigo: escala?.valor.equipe?.codigo ?? null,
    escalado: !!escala?.valor.equipe,
  };
}

export function OcorrenciasDaPessoa({ p, podeEditar }: { p: PerfilCompleto; podeEditar: boolean }) {
  const busca = useSearch({ strict: false }) as { competencia?: string };
  const [competencia, setCompetencia] = useState(busca.competencia ?? hoje().slice(0, 7));
  const celular = useCelular();
  const filtro = { competencia, pessoa: p.id };
  const fixa = comoSugestao(p);
  return (
    <div className="flex flex-col gap-4">
      <SeletorCompetencia competencia={competencia} aoMudar={setCompetencia} />
      {celular ? (
        <ListaCelular filtro={filtro} podeEditar={podeEditar && !!fixa} pessoaFixa={fixa} />
      ) : (
        <Grade filtro={filtro} podeEditar={podeEditar && !!fixa} rotulo={`Ocorrências de ${p.nome} em ${rotuloCompetencia(competencia)}`} pessoaFixa={fixa} />
      )}
    </div>
  );
}
