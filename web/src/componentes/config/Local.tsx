// Escolha do lugar (UF e município) para feriados estaduais e municipais e para o local da casa. O município vem da
// busca do servidor (código IBGE); trocar a UF limpa o município.
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useDeferredValue, useState } from "react";
import { UFS } from "@/api/escala";
import { consultaMunicipios } from "@/api/ficha";
import { Seletor } from "@/componentes/ui/seletor";

export function SeletorUf({ valor, aoMudar, rotulo = "UF" }: { valor: string | null; aoMudar: (uf: string | null) => void; rotulo?: string }) {
  return (
    <Seletor
      rotulo={rotulo}
      opcoes={[{ valor: "", rotulo: "Escolha" }, ...UFS.map((u) => ({ valor: u as string, rotulo: u }))]}
      valor={valor ?? ""}
      aoMudar={(v) => aoMudar(v || null)}
    />
  );
}

export function SeletorMunicipio({
  uf,
  valor,
  rotuloAtual,
  aoMudar,
  rotulo = "Município",
}: {
  uf: string | null;
  valor: string | null;
  rotuloAtual?: string | undefined;
  aoMudar: (ibge: string | null, nome: string | null) => void;
  rotulo?: string;
}) {
  const [termo, setTermo] = useState("");
  const adiado = useDeferredValue(termo);
  const busca = useQuery({ ...consultaMunicipios(uf ?? "", adiado), enabled: !!uf, placeholderData: keepPreviousData });
  const itens = busca.data ?? [];
  return (
    <Seletor
      rotulo={rotulo}
      opcoes={[{ valor: "", rotulo: uf ? "Escolha" : "Escolha a UF" }, ...itens.map((m) => ({ valor: m.codigo_ibge, rotulo: m.nome }))]}
      valor={valor ?? ""}
      {...(rotuloAtual ? { rotuloAtual } : {})}
      aoBuscar={setTermo}
      aoMudar={(v) => aoMudar(v || null, itens.find((m) => m.codigo_ibge === v)?.nome ?? null)}
    />
  );
}
