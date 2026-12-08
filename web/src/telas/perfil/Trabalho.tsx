// Aba "Documentos de trabalho e bancário" (F1, fatia 1b, spec §5.3): PIS, CTPS, registro profissional, banco e PIX.
import { useState } from "react";
import { alterarCampoFicha, opcoesDe, type PerfilCompleto, revelarFicha, ROTULO_PIX, ROTULO_TIPO_CONTA, ROTULO_UF } from "@/api/ficha";
import { alterarCampo, type Revelado, revelar } from "@/api/pessoas";
import { CampoSimples, Linha } from "@/componentes/pessoas/edicao";
import { Bloco, Revelar, SemAcesso, Vazio } from "./comum";

const OPCOES_UF = opcoesDe(ROTULO_UF).map((o) => ({ ...o, rotulo: `${o.valor} · ${o.rotulo}` }));
const sn = (b: boolean | null | undefined) => (b == null ? null : String(b));
const mono = (v: string) => <span className="font-mono tabular-nums">{v}</span>;

/** PIS com a máscara do eSocial (000.00000.00-0), montada só dos dígitos. */
export function formatarPis(d: string): string {
  return d.length === 11 ? `${d.slice(0, 3)}.${d.slice(3, 8)}.${d.slice(8, 10)}-${d.slice(10)}` : d;
}

export function Trabalho({ p, podeEditar }: { p: PerfilCompleto; podeEditar: boolean }) {
  const [pis, setPis] = useState<string | null>(null);
  const [banco, setBanco] = useState<Revelado["bancario"]>(null);
  const t = p.documentos_trabalho;
  const f = (campo: Parameters<typeof CampoSimples>[0]["campo"], rotulo: string, valor: string | null, extra: Partial<Parameters<typeof CampoSimples>[0]> = {}) =>
    p.visivel.pessoal ? (
      <CampoSimples key={campo} pessoa={p} campo={campo} rotulo={rotulo} podeEditar={podeEditar} valor={valor} {...extra} />
    ) : (
      <SemAcesso key={campo} rotulo={rotulo} />
    );
  const b = banco ?? p.bancario;
  // Revelados ficam só nesta tela (o perfil continua mascarado): gravar atualiza o valor mostrado.
  const gravarRevelado =
    (campo: "pis" | "banco" | "agencia" | "conta" | "pix_chave") =>
    async (v: string | null, versao: number) => {
      const r = campo === "pis" ? await alterarCampoFicha(p.id, "pis", v, versao) : await alterarCampo(p.id, campo, v, versao);
      if (campo === "pis") setPis(v?.replace(/\D/g, "") ?? "");
      else setBanco((x) => (x ? { ...x, [campo]: v } : x));
      return r;
    };
  return (
    <div className="grid gap-4 lg:grid-cols-2">
      <Bloco titulo="Documentos de trabalho">
        {!p.visivel.pessoal ? (
          <SemAcesso rotulo="PIS/PASEP" />
        ) : pis !== null ? (
          f("pis", "PIS/PASEP", pis || null, { inputMode: "numeric", formatar: (v) => mono(formatarPis(v)), salvar: gravarRevelado("pis") })
        ) : (
          <Linha rotulo="PIS/PASEP">
            {t.pis_mascarado ? (
              <span className="flex flex-wrap items-center gap-2">
                <span className="font-mono text-texto-suave tabular-nums">{t.pis_mascarado}</span>
                <Revelar rotulo="Revelar" pedir={() => revelarFicha(p.id, "pis")} aoRevelar={(r) => setPis(r.pis ?? "")} />
              </span>
            ) : (
              <CampoSimples pessoa={p} campo="pis" rotulo="PIS/PASEP" podeEditar={podeEditar} valor={null} inputMode="numeric" />
            )}
          </Linha>
        )}
        {f("ctps_numero", "CTPS (número)", t.ctps_numero ?? null, { inputMode: "numeric", formatar: mono, vazio: "Adicionar (a digital usa o CPF)" })}
        {f("ctps_serie", "CTPS (série)", t.ctps_serie ?? null, { inputMode: "numeric", formatar: mono })}
        {f("ctps_uf", "CTPS (UF)", t.ctps_uf ?? null, { tipo: "lista", opcoes: OPCOES_UF })}
        {f("registro_conselho", "Conselho profissional", t.registro_conselho ?? null, { vazio: "Adicionar (ex.: COREN)" })}
        {f("registro_numero", "Registro profissional", t.registro_numero ?? null, { formatar: mono })}
        {f("registro_uf", "UF do registro", t.registro_uf ?? null, { tipo: "lista", opcoes: OPCOES_UF })}
        {f("aposentado", "Aposentado", sn(t.aposentado), { tipo: "simnao" })}
        {f("seguro_desemprego", "Recebe seguro-desemprego", sn(t.seguro_desemprego), { tipo: "simnao" })}
      </Bloco>

      <Bloco titulo="Bancário">
        {!p.visivel.bancario ? (
          <Vazio>Seu acesso não inclui os dados bancários.</Vazio>
        ) : (
          <>
            {banco ? (
              <>
                {f("banco", "Banco", b?.banco ?? null, { salvar: gravarRevelado("banco") })}
                {f("agencia", "Agência", b?.agencia ?? null, { formatar: mono, salvar: gravarRevelado("agencia") })}
                {f("conta", "Conta", b?.conta ?? null, { formatar: mono, salvar: gravarRevelado("conta") })}
                {f("pix_chave", "Chave PIX", b?.pix_chave ?? null, { formatar: mono, salvar: gravarRevelado("pix_chave") })}
              </>
            ) : (
              <>
                <Linha rotulo="Banco">{b?.banco ?? <span className="text-texto-fraco">—</span>}</Linha>
                <Linha rotulo="Agência">{mono(b?.agencia ?? "—")}</Linha>
                <Linha rotulo="Conta">{mono(b?.conta ?? "—")}</Linha>
                <Linha rotulo="Chave PIX">{mono(b?.pix_chave ?? "—")}</Linha>
              </>
            )}
            {f("tipo_conta", "Tipo de conta", p.bancario?.tipo_conta ?? null, { tipo: "lista", opcoes: opcoesDe(ROTULO_TIPO_CONTA) })}
            {f("pix_tipo", "Tipo da chave PIX", p.bancario?.pix_tipo ?? null, { tipo: "lista", opcoes: opcoesDe(ROTULO_PIX) })}
            {b?.conta_situacao && <Linha rotulo="Situação da conta">{b.conta_situacao}</Linha>}
            {p.bancario && !banco && (
              <div className="py-2">
                <Revelar rotulo="Revelar dados bancários" pedir={() => revelar(p.id, "bancario")} aoRevelar={(r) => setBanco(r.bancario ?? null)} />
              </div>
            )}
          </>
        )}
      </Bloco>
    </div>
  );
}
