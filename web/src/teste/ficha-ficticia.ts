// Ficha completa FICTÍCIA (F1, fatia 1b) para o servidor falso: dados claramente inventados; PIS, CEP e telefones
// são gerados na execução. Imita o contrato gerado (schema.d.ts, 1bfaaaa): mesmas formas, rotas e códigos de erro.
// Só importa tipos: roda também direto no Node (prévias com Playwright, empacotado com o esbuild).
import type {
  Adicional,
  Beneficio,
  CategoriaDocumento,
  ClasseSensibilidade,
  ContatoEmergencia,
  ContatoExtra,
  Contribuicao,
  CorRaca,
  DadosAdicional,
  DadosBeneficio,
  DadosContato,
  DadosDependente,
  DadosFerias,
  DadosOcorrencia,
  DadosSensiveis,
  Departamento,
  Documento,
  DocumentosTrabalho,
  EnderecoEstruturado,
  Experiencia,
  Formacao,
  Identificacao,
  NovoDocumento,
  Ocorrencia,
  Pendencia,
  RelacaoDependente,
  Sindicato,
  TipoChavePix,
  TipoConta,
  TipoOcorrencia,
  Uf,
  Visibilidade,
} from "../api/ficha";
import type { PessoaPerfil, Vinculo } from "../api/pessoas";

type Resposta = { status: number; corpo?: unknown };
type Manipulador = (req: Request, p: Record<string, string>) => Resposta | Promise<Resposta>;
export type PapelFicha = "direcao" | "administrativo" | "consulta";

/** Campos que a ficha acrescenta ao perfil e ao vínculo (o resto vem de pessoas-ficticias.ts). */
export type CamposFichaPessoa =
  | "identificacao"
  | "formacao"
  | "documentos_trabalho"
  | "endereco_estruturado"
  | "contato"
  | "sensivel"
  | "contatos_emergencia"
  | "dependentes"
  | "pendencias";
export type CamposFichaVinculo =
  | "versao"
  | "inicio_atividades"
  | "primeiro_emprego"
  | "aso_data"
  | "sindicato"
  | "contribuicao"
  | "departamento"
  | "elegibilidade"
  | "experiencia"
  | "beneficios"
  | "adicionais"
  | "ocorrencias";
type LinhaCargoVista = Vinculo["cargo"][number];
/** A linha de cargo guardada: a confiança é opcional (falso quando ausente). */
export type LinhaCargoInterna = Omit<LinhaCargoVista, "cargo_confianca"> & { cargo_confianca?: boolean };
export type VinculoVistaBase = Omit<Vinculo, CamposFichaVinculo | "cargo" | "versoes"> & {
  cargo: LinhaCargoInterna[];
  versoes: Omit<Vinculo["versoes"], "departamento" | "elegibilidade">;
};
export type PerfilBase = Omit<PessoaPerfil, CamposFichaPessoa | "vinculos" | "visivel"> & { vinculos: VinculoVistaBase[] };

type Nulos<T> = { [K in keyof T]-?: Exclude<T[K], undefined> | null };
export type DependenteInterno = { id: string; nome: string; relacao: RelacaoDependente; data_nascimento: string | null; cpf: string | null };
export type FichaInterna = {
  identificacao: Nulos<Identificacao>;
  formacao: Nulos<Omit<Formacao, "formacao_areas">> & { formacao_areas: string[] };
  trabalho: Nulos<Omit<DocumentosTrabalho, "pis_mascarado">> & { pis: string | null };
  endereco: Nulos<EnderecoEstruturado>;
  contato: Nulos<ContatoExtra>;
  sensivel: Nulos<DadosSensiveis>;
  contatos: ContatoEmergencia[];
  dependentes: DependenteInterno[];
  tipo_conta: TipoConta | null;
  pix_tipo: TipoChavePix | null;
  documentos: Documento[];
};
type OcorrenciaInterna = { id: string; tipo_id: string; inicio: string; fim: string | null; observacao: string | null; ferias: DadosFerias | null; versao: number };
export type FichaVinculoInterna = {
  inicio_atividades: string | null;
  primeiro_emprego: boolean | null;
  aso_data: string | null;
  sindicato_id: string | null;
  contribuicao: Contribuicao | null;
  departamento: Array<{ id: string; inicio: string; fim: string | null; valor: string }>;
  /** F3, fatia 1: o que o vínculo recebe (VA, VT, adiantamento), com vigência. */
  elegibilidade: Vinculo["elegibilidade"];
  experiencia: Omit<Experiencia, "termino_atual"> | null;
  beneficios: Beneficio[];
  adicionais: Adicional[];
  ocorrencias: OcorrenciaInterna[];
  versao_campos: number;
  versao_departamento: number;
  versao_elegibilidade: number;
};

/** O que esta parte precisa do banco do servidor falso (sem depender dele). */
type VinculoBase = {
  id: string;
  tipo: string;
  inicio?: string | null;
  encerramento?: string | null;
  codigo_contabilidade?: string | null;
  especialidade?: string | null;
  cargo: Array<{ valor: { id: string } }>;
  ficha?: FichaVinculoInterna;
};
type PessoaBase = { id: string; nome: string; telefone?: string | null; vinculos: VinculoBase[]; ficha?: FichaInterna };
type TipoInterno = Omit<TipoOcorrencia, "em_uso">;
export type BancoFicha = {
  hoje: string;
  seq: number;
  pessoas: PessoaBase[];
  departamentos: Array<Omit<Departamento, "em_uso">>;
  sindicatos: Array<Omit<Sindicato, "em_uso">>;
  categorias: Array<Omit<CategoriaDocumento, "em_uso">>;
  tiposOcorrencia: TipoInterno[];
  /** Bytes recebidos em POST /arquivos (só o que o registro precisa). */
  arquivos: Record<string, { mime: string; tamanho: number; nome: string | null }>;
};

function aleatorio(semente: number) {
  let s = semente >>> 0;
  return () => {
    s = (s * 1664525 + 1013904223) >>> 0;
    return s / 2 ** 32;
  };
}
const digitos = (r: () => number, n: number) => Array.from({ length: n }, () => Math.floor(r() * 10)).join("");

/** PIS com dígito verificador (pesos 3,2,9,8,7,6,5,4,3,2), gerado na execução. */
function pisFicticio(r: () => number): string {
  const base = `1${digitos(r, 9)}`;
  const pesos = [3, 2, 9, 8, 7, 6, 5, 4, 3, 2];
  const soma = [...base].reduce((t, c, i) => t + Number(c) * pesos[i]!, 0);
  const dv = 11 - (soma % 11);
  return base + String(dv >= 10 ? 0 : dv);
}
function celular(r: () => number): string {
  const n = digitos(r, 8);
  return `(11) 9${n.slice(0, 4)}-${n.slice(4)}`;
}
export function somarDias(d: string, n: number): string {
  const x = new Date(`${d}T12:00:00Z`);
  x.setUTCDate(x.getUTCDate() + n);
  return x.toISOString().slice(0, 10);
}
function idadeEm(nasc: string, d: string): number {
  const [a, m, di] = nasc.split("-").map(Number) as [number, number, number];
  const [ha, hm, hd] = d.split("-").map(Number) as [number, number, number];
  return ha - a - (hm < m || (hm === m && hd < di) ? 1 : 0);
}
const mascarar = (t: string | null) => (t ? `••••${t.slice(-2)}` : null);
const mascararCpf = (c: string | null) => (c ? `•••.•••.•••-${c.slice(-2)}` : null);

export function cadastrosFicha(): Pick<BancoFicha, "departamentos" | "sindicatos" | "categorias" | "tiposOcorrencia" | "arquivos"> {
  const cat = (id: string, nome: string, classe_sensibilidade: ClasseSensibilidade, exige_validade: boolean, ordem: number) => ({
    id,
    nome,
    classe_sensibilidade,
    exige_validade,
    ordem,
    ativa: true,
    retencao: null,
  });
  const tipo = (id: string, nome: string, efeito: "ferias" | "afastamento", classe_sensibilidade: ClasseSensibilidade): TipoInterno => ({
    id,
    nome,
    efeito,
    classe_sensibilidade,
    atalho: null,
    ativo: true,
  });
  return {
    departamentos: [
      { id: "d-cuidados", nome: "Cuidados", ativo: true },
      { id: "d-cozinha", nome: "Cozinha", ativo: true },
      { id: "d-servicos", nome: "Serviços gerais", ativo: true },
      { id: "d-adm", nome: "Administração", ativo: true },
      { id: "d-antigo", nome: "Lavanderia externa", ativo: false },
    ],
    sindicatos: [
      { id: "s-saude", nome: "Sindicato Fictício da Saúde", cnpj: null, ativo: true },
      { id: "s-hotelaria", nome: "Sindicato Exemplo de Hotelaria", cnpj: null, ativo: true },
    ],
    // As mesmas da migração 0007 do servidor.
    categorias: [
      cat("cat-pessoais", "Pessoais/Identidade", "pessoal", false, 10),
      cat("cat-admissionais", "Admissionais", "pessoal", false, 20),
      cat("cat-aso", "ASO", "saude", true, 30),
      cat("cat-contrato", "Contrato e aditivos", "pessoal", false, 40),
      cat("cat-ferias", "Férias", "geral", false, 50),
      cat("cat-afastamento", "Afastamento", "saude", false, 60),
      cat("cat-certificado", "Certificado", "geral", false, 70),
      cat("cat-outros", "Outros", "pessoal", false, 90),
    ],
    tiposOcorrencia: [
      tipo("to-ferias", "Férias", "ferias", "geral"),
      tipo("to-doenca", "Afastamento por doença", "afastamento", "saude"),
      tipo("to-acidente", "Acidente de trabalho", "afastamento", "saude"),
      tipo("to-maternidade", "Licença-maternidade", "afastamento", "saude"),
      tipo("to-paternidade", "Licença-paternidade", "afastamento", "geral"),
      tipo("to-nao-remunerada", "Licença não remunerada", "afastamento", "geral"),
      tipo("to-outro", "Outro afastamento", "afastamento", "geral"),
    ],
    arquivos: {},
  };
}

export function fichaVazia(): FichaInterna {
  return {
    identificacao: {
      rg_orgao: null,
      rg_uf: null,
      genero: null,
      estado_civil: null,
      cnh_numero: null,
      cnh_categoria: null,
      nacionalidade: null,
      nome_mae: null,
      nome_pai: null,
      nascimento_pais: null,
      nascimento_uf: null,
      nascimento_cidade: null,
      nascimento_municipio: null,
    },
    formacao: { escolaridade: null, formacao_conclusao: null, formacao_areas: [] },
    trabalho: {
      pis: null,
      ctps_numero: null,
      ctps_serie: null,
      ctps_uf: null,
      registro_numero: null,
      registro_conselho: null,
      registro_uf: null,
      aposentado: null,
      seguro_desemprego: null,
    },
    endereco: { cep: null, logradouro: null, endereco_numero: null, complemento: null, bairro: null, cidade: null, uf: null },
    contato: { whatsapp: null, whatsapp_mesmo_telefone: null, telefone_alternativo: null },
    sensivel: { cor_raca: null, pcd: null, pcd_tipo: null, pcd_observacao: null },
    contatos: [],
    dependentes: [],
    tipo_conta: null,
    pix_tipo: null,
    documentos: [],
  };
}

export function fichaVinculoVazia(inicio: string | null): FichaVinculoInterna {
  return {
    inicio_atividades: inicio,
    primeiro_emprego: null,
    aso_data: null,
    sindicato_id: null,
    contribuicao: null,
    departamento: [],
    elegibilidade: [],
    experiencia: null,
    beneficios: [],
    adicionais: [],
    ocorrencias: [],
    versao_campos: 1,
    versao_departamento: 1,
    versao_elegibilidade: 1,
  };
}

const UFS: Uf[] = ["SP", "MG", "BA", "PR", "PE", "RJ", "CE"];
const CORES: CorRaca[] = ["parda", "branca", "preta", "parda", "branca", "amarela", "nao_informado"];
const DEPARTAMENTO_DO_CARGO: Record<string, string> = {
  "c-cuidador": "d-cuidados",
  "c-tecnico": "d-cuidados",
  "c-enfermeiro": "d-cuidados",
  "c-fisio": "d-cuidados",
  "c-cozinha": "d-cozinha",
  "c-limpeza": "d-servicos",
  "c-lavanderia": "d-servicos",
};

function novoDocumento(
  b: Pick<BancoFicha, "categorias">,
  id: string,
  d: { titulo: string; categoria_id: string; data_referencia: string | null; valido_ate: string | null; observacao: string | null },
  arquivo: { mime: string; tamanho: number; nome: string | null },
  em: string,
  por: string,
  hoje: string,
): Documento {
  const c = b.categorias.find((x) => x.id === d.categoria_id)!;
  return {
    id,
    titulo: d.titulo,
    categoria_id: c.id,
    categoria_nome: c.nome,
    classe_sensibilidade: c.classe_sensibilidade,
    estado: "ativo",
    data_referencia: d.data_referencia,
    valido_ate: d.valido_ate,
    vencido: !!d.valido_ate && d.valido_ate < hoje,
    observacao: d.observacao,
    criado_em: em,
    criado_por: por,
    lixeira_em: null,
    versao: 1,
    versoes: [{ n: 1, mime: arquivo.mime, tamanho: arquivo.tamanho, nome_original: arquivo.nome, enviado_em: em, enviado_por: por, derivado: false }],
    ligacoes: [],
    pessoa_id: null,
    pessoa_nome: null,
    origem: "upload",
    grupo_origem: "Enviados pelo computador",
    caminho_origem: null,
    data_sugerida: null,
    data_sugerida_origem: null,
    paginas: [{ n: 1, mime: arquivo.mime, tamanho: arquivo.tamanho, nome_original: arquivo.nome }],
    pdf_derivado: "nao_se_aplica",
    descarte: null,
    duplicata_de: [],
    duplicata_mantida: false,
    selo_backup: { protegido: false, protegido_em: null, texto: "Salvo, ainda não protegido" },
  };
}

/** Preenche a ficha das pessoas já criadas (deterministicamente). */
export function preencherFichas(b: BancoFicha) {
  const r = aleatorio(29);
  let n = 0;
  const doc = (titulo: string, cat: string, ref: string, validade: string | null = null, mime = "application/pdf") =>
    novoDocumento(
      b,
      `doc-${++n}`,
      { titulo, categoria_id: cat, data_referencia: ref, valido_ate: validade, observacao: null },
      { mime, tamanho: 80_000 + Math.floor(r() * 900_000), nome: null },
      `${ref}T13:00:00.000Z`,
      "Ana Sintética",
      b.hoje,
    );
  b.pessoas.forEach((p, i) => {
    const f = fichaVazia();
    p.ficha = f;
    const externo = p.vinculos.every((v) => v.tipo === "externo_extra");
    for (const v of p.vinculos) v.ficha = fichaVinculoVazia(v.inicio ?? null);
    if (externo) {
      f.pix_tipo = "aleatoria";
      return;
    }
    const uf = UFS[i % UFS.length]!;
    const sobrenome = p.nome.split(" ").at(-1)!;
    f.identificacao = {
      rg_orgao: "SSP",
      rg_uf: uf,
      genero: i % 3 === 1 ? "masculino" : i % 11 === 0 ? "nao_informado" : "feminino",
      estado_civil: (["solteiro", "casado", "divorciado", "casado", "viuvo"] as const)[i % 5]!,
      cnh_numero: i % 4 === 0 ? digitos(r, 11) : null,
      cnh_categoria: i % 4 === 0 ? (i % 8 === 0 ? "AB" : "B") : null,
      nacionalidade: "Brasileira",
      nome_mae: `Maria ${sobrenome}`,
      nome_pai: i % 5 === 3 ? null : `José ${sobrenome}`,
      nascimento_pais: "Brasil",
      nascimento_uf: uf,
      nascimento_cidade: "Cidade Exemplo",
      nascimento_municipio: null,
    };
    const cargo = p.vinculos[0]?.cargo[0]?.valor.id ?? "";
    const tecnico = cargo === "c-tecnico" || cargo === "c-enfermeiro";
    f.formacao = {
      escolaridade: cargo === "c-enfermeiro" ? "09" : tecnico ? "07" : i % 3 === 0 ? "05" : "07",
      formacao_conclusao: tecnico ? `20${10 + (i % 12)}-12-15` : null,
      formacao_areas: tecnico ? ["Técnico em enfermagem"] : cargo === "c-cuidador" ? ["Cuidador de idosos", "Primeiros socorros"] : [],
    };
    f.trabalho = {
      pis: pisFicticio(r),
      ctps_numero: i % 3 === 0 ? null : digitos(r, 7),
      ctps_serie: i % 3 === 0 ? null : digitos(r, 4),
      ctps_uf: i % 3 === 0 ? null : uf,
      registro_numero: tecnico ? digitos(r, 6) : null,
      registro_conselho: tecnico ? "COREN" : null,
      registro_uf: tecnico ? "SP" : null,
      aposentado: i === 12,
      seguro_desemprego: false,
    };
    f.endereco = {
      cep: digitos(r, 8),
      logradouro: `Rua Fictícia ${String.fromCharCode(65 + (i % 20))}`,
      endereco_numero: String(10 + i * 7),
      complemento: i % 4 === 2 ? "Casa 2" : null,
      bairro: "Bairro Exemplo",
      cidade: "Cidade Exemplo",
      uf: "SP",
    };
    f.contato = { whatsapp: null, whatsapp_mesmo_telefone: i % 6 !== 5, telefone_alternativo: i % 5 === 0 ? celular(r) : null };
    f.sensivel = {
      cor_raca: CORES[i % CORES.length]!,
      pcd: i === 4,
      pcd_tipo: i === 4 ? "Auditiva" : null,
      pcd_observacao: i === 4 ? "Usa aparelho auditivo; preferir mensagens escritas." : null,
    };
    f.contatos = [
      { id: `ce-${p.id}-1`, nome: `Maria ${sobrenome}`, relacao: "Mãe", celular: celular(r), ordem: 1 },
      ...(i % 2 === 0 ? [{ id: `ce-${p.id}-2`, nome: `Paulo ${sobrenome}`, relacao: "Irmão", celular: celular(r), ordem: 2 }] : []),
    ];
    if (i % 3 === 0)
      f.dependentes = [
        { id: `dp-${p.id}-1`, nome: `Lucas ${sobrenome}`, relacao: "filho", data_nascimento: `20${12 + (i % 10)}-0${1 + (i % 9)}-1${i % 9}`, cpf: null },
        ...(i % 2 === 0
          ? [{ id: `dp-${p.id}-2`, nome: `Sofia ${sobrenome}`, relacao: "filho" as const, data_nascimento: `2019-0${1 + (i % 9)}-2${i % 9}`, cpf: null }]
          : []),
      ];
    f.tipo_conta = i % 4 === 1 ? "poupanca" : "corrente";
    f.pix_tipo = i % 2 === 0 ? "cpf" : "telefone";

    for (const v of p.vinculos) {
      const fv = v.ficha!;
      const inicio = v.inicio ?? null;
      if (!inicio) continue;
      const cargoV = v.cargo[0]?.valor.id ?? "";
      fv.primeiro_emprego = i % 9 === 3;
      fv.aso_data = somarDias(inicio, -5);
      fv.sindicato_id = v.tipo === "clt" ? (DEPARTAMENTO_DO_CARGO[cargoV] === "d-cuidados" ? "s-saude" : "s-hotelaria") : null;
      fv.contribuicao = v.tipo === "clt" ? { situacao: i % 4 === 0 ? "autorizada" : "nao_informado", valor_centavos: null, percentual: null, observacao: null } : null;
      const dep = DEPARTAMENTO_DO_CARGO[cargoV];
      if (dep) fv.departamento = [{ id: `vd-${v.id}`, inicio, fim: null, valor: dep }];
      if (v.tipo === "clt")
        fv.beneficios = [
          { id: `bn-${v.id}-vt`, tipo: "vt", modalidade: "Cartão", quantidade: 2, descricao: "Ida e volta, ônibus municipal", inicio, fim: null, versao: 1 },
          ...(i % 2 === 0
            ? [{ id: `bn-${v.id}-va`, tipo: "va" as const, modalidade: "Cesta", quantidade: 1, descricao: "Cesta básica mensal", inicio, fim: null, versao: 1 }]
            : []),
        ];
      // Adicionais de exemplo (só registro; o cálculo fica para a F3).
      if (v.tipo === "clt" && i % 3 === 0)
        fv.adicionais = [{ id: `ad-${v.id}-ins`, tipo: "insalubridade", parametros: "Grau médio", observacao: null, inicio, fim: null, versao: 1 }];
      if (v.tipo === "clt" && i % 4 === 1)
        fv.adicionais = [...fv.adicionais, { id: `ad-${v.id}-adi`, tipo: "adiantamento", parametros: null, observacao: "Pediu na admissão", inicio, fim: null, versao: 1 }];
    }
    f.documentos = [
      doc("RG e CPF", "cat-pessoais", "2019-03-10", null, "image/jpeg"),
      doc("Contrato de trabalho", "cat-contrato", p.vinculos[0]?.inicio ?? b.hoje),
      doc("ASO periódico", "cat-aso", "2026-06-15", "2027-06-15"),
    ];
  });

  // Casos para a tela: férias registradas, um afastamento vigente, uma experiência com prorrogação e um ASO vencido.
  const v = (n: number) => b.pessoas[n - 1]!.vinculos[0]!.ficha!;
  v(1).ocorrencias.push({
    id: "oc-1",
    tipo_id: "to-ferias",
    inicio: "2026-07-01",
    fim: "2026-07-30",
    observacao: null,
    ferias: { aquisitivo_inicio: "2025-01-01", aquisitivo_fim: "2025-12-31", dias: 30, abono_pecuniario: false },
    versao: 1,
  });
  v(12).ocorrencias.push({
    id: "oc-2",
    tipo_id: "to-doenca",
    inicio: somarDias(b.hoje, -10),
    fim: somarDias(b.hoje, 35),
    observacao: "Atestado entregue na recepção.",
    ferias: null,
    versao: 1,
  });
  const readm = b.pessoas[5]!.vinculos[0]!;
  readm.ficha!.experiencia = {
    id: "ex-1",
    inicio: readm.inicio!,
    duracao_dias: 45,
    termino: somarDias(readm.inicio!, 44),
    observacao: null,
    versao: 1,
    prorrogacoes: [
      {
        id: "pr-1",
        novo_termino: somarDias(readm.inicio!, 89),
        data_prorrogacao: somarDias(readm.inicio!, 40),
        observacao: "Prorrogada por mais 45 dias.",
      },
    ],
  };
  const aso = b.pessoas[1]!.ficha!.documentos.find((d) => d.categoria_id === "cat-aso")!;
  aso.valido_ate = somarDias(b.hoje, -7);
  aso.vencido = true;
}

/** O falso não cria tipos de ocorrência: o efeito sai da lista fixa. */
const TIPOS = cadastrosFicha().tiposOcorrencia;

/** Afastamento vigente na data (o servidor troca `ativo` por `afastado`). */
export function afastadoEm(v: VinculoBase, d: string): boolean {
  return !!v.ficha?.ocorrencias.some((o) => TIPOS.find((t) => t.id === o.tipo_id)?.efeito === "afastamento" && o.inicio <= d && (o.fim == null || d <= o.fim));
}

function visibilidade(papel: PapelFicha): Visibilidade {
  const pleno = papel !== "consulta";
  return { pessoal: pleno, remuneracao: pleno, bancario: pleno, beneficios: pleno, saude: pleno, sensivel: pleno, documentos: pleno };
}
const veClasse = (vis: Visibilidade, c: ClasseSensibilidade) => c === "geral" || (c in vis && vis[c as keyof Visibilidade]);

const terminoAtual = (e: Omit<Experiencia, "termino_atual">) => e.prorrogacoes.at(-1)?.novo_termino ?? e.termino;

function pendencias(b: BancoFicha, p: PessoaBase, papel: PapelFicha): Pendencia[] {
  const lista: Pendencia[] = [];
  for (const v of p.vinculos) {
    const e = v.ficha?.experiencia;
    if (!e || v.encerramento) continue;
    const fim = terminoAtual(e);
    if (fim < b.hoje) continue;
    if (fim <= somarDias(b.hoje, 15)) lista.push({ tipo: "experiencia_vencendo", texto: "Experiência termina em breve", data: fim, alvo_id: e.id });
  }
  for (const d of documentosVisiveis(p, papel))
    if (d.valido_ate && d.valido_ate < b.hoje) lista.push({ tipo: "documento_vencido", texto: `${d.titulo} vencido`, data: d.valido_ate, alvo_id: d.id });
  return lista;
}

function documentosVisiveis(p: PessoaBase, papel: PapelFicha, lixeira = false): Documento[] {
  const vis = visibilidade(papel);
  return (p.ficha?.documentos ?? []).filter((d) => (lixeira ? d.estado === "lixeira" : d.estado === "ativo") && veClasse(vis, d.classe_sensibilidade));
}

function ocorrenciaVista(b: BancoFicha, o: OcorrenciaInterna, vis: Visibilidade): Ocorrencia {
  const t = b.tiposOcorrencia.find((x) => x.id === o.tipo_id)!;
  const ve = veClasse(vis, t.classe_sensibilidade);
  return {
    id: o.id,
    efeito: t.efeito,
    completa: ve,
    tipo_id: ve ? t.id : null,
    tipo_nome: ve ? t.nome : "Ausência",
    inicio: o.inicio,
    fim: o.fim,
    observacao: ve ? o.observacao : null,
    ferias: ve ? o.ferias : null,
    versao: o.versao,
  };
}

/** Junta a ficha ao perfil que o servidor falso já monta. */
export function completarPerfil(b: BancoFicha, p: PessoaBase, base: PerfilBase, papel: PapelFicha): PessoaPerfil {
  const f = p.ficha ?? fichaVazia();
  const vis = visibilidade(papel);
  const pessoal = <T>(x: T, vazio: T) => (vis.pessoal ? x : vazio);
  const ref = (id: string | null, lista: Array<{ id: string; nome: string }>) => {
    const x = id ? lista.find((y) => y.id === id) : undefined;
    return x ? { id: x.id, nome: x.nome } : null;
  };
  const { pis, ...trabalho } = f.trabalho;
  return {
    ...base,
    visivel: vis,
    bancario: base.bancario ? { ...base.bancario, tipo_conta: f.tipo_conta, pix_tipo: f.pix_tipo } : null,
    identificacao: vis.pessoal ? f.identificacao : { ...fichaVazia().identificacao, nacionalidade: f.identificacao.nacionalidade },
    formacao: f.formacao,
    documentos_trabalho: pessoal({ ...trabalho, pis_mascarado: mascarar(pis) }, { ...fichaVazia().trabalho, pis_mascarado: null }),
    endereco_estruturado: pessoal(f.endereco, fichaVazia().endereco),
    contato: pessoal(f.contato, fichaVazia().contato),
    sensivel: vis.sensivel ? { cor_raca: f.sensivel.cor_raca != null, deficiencia: f.sensivel.pcd != null } : null,
    contatos_emergencia: pessoal(f.contatos, []),
    dependentes: pessoal(
      f.dependentes.map(({ cpf, ...d }) => ({ ...d, idade: d.data_nascimento ? idadeEm(d.data_nascimento, b.hoje) : null, cpf_mascarado: mascararCpf(cpf) })),
      [],
    ),
    pendencias: pendencias(b, p, papel),
    vinculos: base.vinculos.map((vb) => {
      const v = p.vinculos.find((x) => x.id === vb.id)!;
      const fv = v.ficha ?? fichaVinculoVazia(v.inicio ?? null);
      return {
        ...vb,
        cargo: vb.cargo.map((l) => ({ ...l, cargo_confianca: l.cargo_confianca ?? false })),
        versao: fv.versao_campos,
        versoes: { ...vb.versoes, departamento: `d${fv.versao_departamento}`, elegibilidade: `el${fv.versao_elegibilidade}` },
        inicio_atividades: fv.inicio_atividades,
        primeiro_emprego: fv.primeiro_emprego,
        aso_data: fv.aso_data,
        sindicato: vis.pessoal ? ref(fv.sindicato_id, b.sindicatos) : null,
        contribuicao: vis.pessoal ? fv.contribuicao : null,
        departamento: fv.departamento.map((l) => ({ ...l, valor: ref(l.valor, b.departamentos)! })),
        elegibilidade: vis.beneficios ? fv.elegibilidade : [],
        experiencia: fv.experiencia ? { ...fv.experiencia, termino_atual: terminoAtual(fv.experiencia) } : null,
        beneficios: vis.beneficios ? fv.beneficios : [],
        adicionais: vis.remuneracao ? [...fv.adicionais].sort((x, y) => x.tipo.localeCompare(y.tipo) || y.inicio.localeCompare(x.inicio)) : [],
        ocorrencias: fv.ocorrencias.map((o) => ocorrenciaVista(b, o, vis)).sort((x, y) => y.inicio.localeCompare(x.inicio)),
      };
    }),
  };
}

/** Alguns municípios para a busca falsa (o servidor tem a lista do IBGE). */
export const MUNICIPIOS_FICTICIOS = [
  { codigo_ibge: "3550308", nome: "São Paulo", uf: "SP" },
  { codigo_ibge: "3548500", nome: "Santos", uf: "SP" },
  { codigo_ibge: "3509502", nome: "Campinas", uf: "SP" },
  { codigo_ibge: "2927408", nome: "Salvador", uf: "BA" },
] as const;
const semAcento = (t: string) => t.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
export function buscarMunicipiosFalso(uf: string, q: string) {
  const t = semAcento(q.trim());
  const daUf = MUNICIPIOS_FICTICIOS.filter((m) => m.uf === uf && semAcento(m.nome).includes(t));
  return [...daUf.filter((m) => semAcento(m.nome).startsWith(t)), ...daUf.filter((m) => !semAcento(m.nome).startsWith(t))].slice(0, 20);
}

/** Onde mora um campo da ficha no PATCH de pessoa (`null`: não é da ficha). */
export function alvoFicha(p: PessoaBase, campo: string): { obj: Record<string, unknown>; chave: string } | null {
  const f = (p.ficha ??= fichaVazia());
  if (campo === "pis") return { obj: f.trabalho as unknown as Record<string, unknown>, chave: "pis" };
  if (campo === "tipo_conta" || campo === "pix_tipo") return { obj: f as unknown as Record<string, unknown>, chave: campo };
  for (const parte of [f.identificacao, f.formacao, f.trabalho, f.endereco, f.contato, f.sensivel] as Array<Record<string, unknown>>)
    if (campo in parte) return { obj: parte, chave: campo };
  return null;
}

/** Normaliza o valor do PATCH como o servidor guarda (só dígitos no PIS, CEP e CNH; lista vazia nas áreas). */
export function lerValorFicha(campo: string, valor: unknown): unknown {
  if (valor == null) return campo === "formacao_areas" ? [] : null;
  if ((campo === "pis" || campo === "cep" || campo === "cnh_numero") && typeof valor === "string") return valor.replace(/\D/g, "");
  return valor;
}

export function rotasFicha(
  b: BancoFicha,
  { papel, usuario, perfilDe }: { papel: PapelFicha; usuario: string; perfilDe: (pessoaId: string) => unknown },
): Record<string, Manipulador> {
  const json = (status: number, corpo?: unknown): Resposta => ({ status, corpo });
  const proibido = () => json(403, { erro: "proibido", mensagem: "sem permissão" });
  const naoEncontrado = () => json(404, { erro: "nao_encontrado", mensagem: "não encontrado" });
  const invalido = (mensagem: string) => json(422, { erro: "invalido", mensagem });
  const conflito = (erro: string, mensagem: string) => json(409, { erro, mensagem });
  const criado = (id: string) => json(201, { id });
  const podeEditar = papel !== "consulta";
  const direcao = papel === "direcao";
  const vis = visibilidade(papel);
  const achar = (id: string) => b.pessoas.find((p) => p.id === id);
  const acharVinculo = (id: string) => {
    for (const p of b.pessoas) {
      const v = p.vinculos.find((x) => x.id === id);
      if (v) return { p, v, f: (v.ficha ??= fichaVinculoVazia(v.inicio ?? null)) };
    }
    return undefined;
  };
  /** Acha um item de lista dentro das fichas; devolve a pessoa dona para responder com o perfil. */
  const naFicha = <T extends { id: string }>(id: string, lista: (p: PessoaBase) => T[] | undefined) => {
    for (const p of b.pessoas) {
      const x = lista(p)?.find((y) => y.id === id);
      if (x) return { p, x };
    }
    return undefined;
  };
  const doVinculo = <T extends { id: string }>(id: string, lista: (f: FichaVinculoInterna) => T[]) =>
    naFicha(id, (p) => p.vinculos.flatMap((v) => (v.ficha ? lista(v.ficha) : [])));
  const vinculoDe = <T extends { id: string }>(id: string, lista: (f: FichaVinculoInterna) => T[]) => {
    for (const p of b.pessoas) for (const v of p.vinculos) if (v.ficha && lista(v.ficha).some((x) => x.id === id)) return { p, f: v.ficha };
    return undefined;
  };
  const perfil = (p: PessoaBase) => json(200, perfilDe(p.id));
  const emUso = {
    departamento: (id: string) => b.pessoas.filter((p) => p.vinculos.some((v) => v.ficha?.departamento.some((l) => l.valor === id))).length,
    sindicato: (id: string) => b.pessoas.filter((p) => p.vinculos.some((v) => v.ficha?.sindicato_id === id)).length,
    categoria: (id: string) => b.pessoas.reduce((t, p) => t + (p.ficha?.documentos.filter((d) => d.categoria_id === id).length ?? 0), 0),
    tipo: (id: string) => b.pessoas.reduce((t, p) => t + p.vinculos.reduce((u, v) => u + (v.ficha?.ocorrencias.filter((o) => o.tipo_id === id).length ?? 0), 0), 0),
  };
  const nomeLivre = (lista: Array<{ id: string; nome: string }>, nome: string, id?: string) =>
    !lista.some((x) => x.id !== id && x.nome.toLocaleLowerCase("pt-BR") === nome.toLocaleLowerCase("pt-BR"));
  const ate = (inicio: string, fim: string | null | undefined) => !fim || fim >= inicio;

  const nomeResponsavel = (id: string | null | undefined) => (id ? (b.pessoas.find((p) => p.id === id)?.nome ?? null) : null);
  return {
    "POST /api/v1/pessoas/:id/revelar": async (req, { id }) => {
      const p = achar(id!);
      if (!p) return naoEncontrado();
      const { campo, dependente_id } = (await req.json()) as { campo: string; dependente_id?: string };
      if (!podeEditar) return proibido();
      if (campo === "sensivel") return json(200, { sensivel: p.ficha?.sensivel ?? fichaVazia().sensivel });
      if (campo === "pis") return json(200, { pis: p.ficha?.trabalho.pis ?? null });
      if (campo === "dependente_cpf") {
        const d = p.ficha?.dependentes.find((x) => x.id === dependente_id);
        return d ? json(200, { cpf: d.cpf }) : naoEncontrado();
      }
      return invalido("campo desconhecido");
    },
    "PATCH /api/v1/vinculos/:id": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const a = acharVinculo(id!);
      if (!a) return naoEncontrado();
      const { campo, valor, versao } = (await req.json()) as { campo: string; valor: unknown; versao: number };
      if (versao !== a.f.versao_campos)
        return json(409, { erro: "conflito_campo", mensagem: "este campo foi alterado por outra pessoa enquanto você editava", campo, versao: a.f.versao_campos });
      const f = a.f as unknown as Record<string, unknown>;
      const texto = typeof valor === "string" ? valor.trim() || null : null;
      if (campo === "primeiro_emprego") f[campo] = typeof valor === "boolean" ? valor : null;
      else if (campo === "inicio_atividades" || campo === "aso_data" || campo === "sindicato_id") f[campo] = texto;
      else if (campo === "codigo_contabilidade" || campo === "especialidade") (a.v as Record<string, unknown>)[campo] = texto;
      else if (campo.startsWith("contribuicao_")) {
        const c = (a.f.contribuicao ??= { situacao: "nao_informado", valor_centavos: null, percentual: null, observacao: null }) as Record<string, unknown>;
        const chave = campo.slice("contribuicao_".length);
        if (chave === "valor_centavos" || chave === "percentual") {
          if (valor != null && typeof valor !== "number") return invalido("informe um número");
          c[chave] = valor ?? null;
        } else c[chave] = texto ?? (chave === "situacao" ? "nao_informado" : null);
      } else return invalido("campo desconhecido");
      a.f.versao_campos++;
      return perfil(a.p);
    },
    "POST /api/v1/vinculos/:id/departamento": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const a = acharVinculo(id!);
      if (!a) return naoEncontrado();
      const c = (await req.json()) as { valor: string; a_partir_de: string; tipo: "mudanca" | "correcao"; motivo: string | null; versao?: string | null };
      if (c.versao != null && c.versao !== `d${a.f.versao_departamento}`) return conflito("vigencia_alterada", "o departamento mudou desde que você abriu");
      if (!b.departamentos.some((d) => d.id === c.valor && d.ativo)) return invalido("departamento inexistente");
      const lista = a.f.departamento;
      const atual = lista.find((l) => (l.inicio == null || l.inicio <= c.a_partir_de) && (l.fim == null || c.a_partir_de < l.fim));
      if (c.tipo === "correcao" && atual) atual.valor = c.valor;
      else if (atual && atual.inicio === c.a_partir_de) return invalido("nesta data, use correção");
      else {
        if (atual) atual.fim = c.a_partir_de;
        lista.push({ id: `vd-${++b.seq}`, inicio: c.a_partir_de, fim: null, valor: c.valor });
        lista.sort((x, y) => (x.inicio ?? "").localeCompare(y.inicio ?? ""));
      }
      a.f.versao_departamento++;
      return perfil(a.p);
    },
    // F3, fatia 1: mesma regra da série de departamento (mudança fecha a linha na data; correção troca no lugar).
    "POST /api/v1/vinculos/:id/elegibilidade": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const a = acharVinculo(id!);
      if (!a) return naoEncontrado();
      const c = (await req.json()) as { valor: Vinculo["elegibilidade"][number]["valor"]; a_partir_de: string; tipo: "mudanca" | "correcao"; versao?: string | null };
      if (c.versao != null && c.versao !== `el${a.f.versao_elegibilidade}`) return conflito("vigencia_alterada", "a elegibilidade mudou desde que você abriu");
      const valor = { ...c.valor, vt_passagens_dia: c.valor.vt ? (c.valor.vt_passagens_dia ?? 2) : null };
      if (valor.vt_passagens_dia != null && !(valor.vt_passagens_dia >= 1 && valor.vt_passagens_dia <= 20)) return invalido("passagens de 1 a 20");
      const lista = a.f.elegibilidade;
      const atual = lista.find((l) => (l.inicio == null || l.inicio <= c.a_partir_de) && (l.fim == null || c.a_partir_de < l.fim));
      if (c.tipo === "correcao" && atual) atual.valor = valor;
      else if (atual && atual.inicio === c.a_partir_de) return invalido("nesta data, use correção");
      else {
        const fimAntigo = atual?.fim ?? null;
        if (atual) atual.fim = c.a_partir_de;
        lista.push({ id: `vel-${++b.seq}`, inicio: c.a_partir_de, fim: fimAntigo, valor });
        lista.sort((x, y) => (x.inicio ?? "").localeCompare(y.inicio ?? ""));
      }
      a.f.versao_elegibilidade++;
      return perfil(a.p);
    },
    "PUT /api/v1/vinculos/:id/experiencia": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const a = acharVinculo(id!);
      if (!a) return naoEncontrado();
      const e = (await req.json()) as { inicio: string; duracao_dias: number; observacao?: string | null; versao?: number | null };
      if (!(e.duracao_dias >= 1 && e.duracao_dias <= 3650)) return invalido("a duração vai de 1 a 3650 dias");
      const antes = a.f.experiencia;
      if (antes && e.versao != null && e.versao !== antes.versao) return conflito("registro_alterado", "a experiência mudou desde que você abriu");
      a.f.experiencia = {
        id: antes?.id ?? `ex-${++b.seq}`,
        inicio: e.inicio,
        duracao_dias: e.duracao_dias,
        termino: somarDias(e.inicio, e.duracao_dias - 1),
        observacao: e.observacao ?? null,
        prorrogacoes: antes?.prorrogacoes ?? [],
        versao: (antes?.versao ?? 0) + 1,
      };
      return perfil(a.p);
    },
    "DELETE /api/v1/vinculos/:id/experiencia": (_req, { id }) => {
      if (!podeEditar) return proibido();
      const a = acharVinculo(id!);
      if (!a) return naoEncontrado();
      if (!a.f.experiencia) return conflito("sem_experiencia", "o vínculo não tem experiência registrada");
      a.f.experiencia = null;
      return perfil(a.p);
    },
    "POST /api/v1/vinculos/:id/experiencia/prorrogacoes": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const a = acharVinculo(id!);
      if (!a) return naoEncontrado();
      const e = a.f.experiencia;
      if (!e) return conflito("sem_experiencia", "registre a experiência antes de prorrogar");
      const pr = (await req.json()) as { novo_termino: string; data_prorrogacao: string; observacao?: string | null };
      if (pr.novo_termino <= terminoAtual(e)) return invalido("o novo término precisa ser depois do término atual");
      const novo = { id: `pr-${++b.seq}`, novo_termino: pr.novo_termino, data_prorrogacao: pr.data_prorrogacao, observacao: pr.observacao ?? null };
      e.prorrogacoes.push(novo);
      return criado(novo.id);
    },
    "DELETE /api/v1/prorrogacoes/:id": (_req, { id }) => {
      if (!podeEditar) return proibido();
      for (const p of b.pessoas)
        for (const v of p.vinculos) {
          const e = v.ficha?.experiencia;
          if (e?.prorrogacoes.some((x) => x.id === id)) {
            e.prorrogacoes = e.prorrogacoes.filter((x) => x.id !== id);
            return perfil(p);
          }
        }
      return naoEncontrado();
    },
    "POST /api/v1/pessoas/:id/contatos-emergencia": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const p = achar(id!);
      if (!p) return naoEncontrado();
      const c = (await req.json()) as DadosContato;
      if (!c.nome?.trim() || !c.celular?.trim()) return invalido("informe o nome e o celular");
      const f = (p.ficha ??= fichaVazia());
      const novo = { nome: c.nome.trim(), celular: c.celular.trim(), relacao: c.relacao ?? null, id: `ce-${++b.seq}`, ordem: c.ordem ?? f.contatos.length + 1 };
      f.contatos.push(novo);
      return criado(novo.id);
    },
    "PATCH /api/v1/contatos-emergencia/:id": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const a = naFicha(id!, (p) => p.ficha?.contatos);
      if (!a) return naoEncontrado();
      Object.assign(a.x, (await req.json()) as DadosContato);
      return perfil(a.p);
    },
    "DELETE /api/v1/contatos-emergencia/:id": (_req, { id }) => {
      if (!podeEditar) return proibido();
      const a = naFicha(id!, (p) => p.ficha?.contatos);
      if (!a) return naoEncontrado();
      a.p.ficha!.contatos = a.p.ficha!.contatos.filter((c) => c.id !== id);
      return perfil(a.p);
    },
    "POST /api/v1/pessoas/:id/dependentes": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const p = achar(id!);
      if (!p) return naoEncontrado();
      const d = (await req.json()) as DadosDependente;
      if (!d.nome?.trim()) return invalido("informe o nome");
      const novo = { id: `dp-${++b.seq}`, nome: d.nome.trim(), relacao: d.relacao, data_nascimento: d.data_nascimento ?? null, cpf: d.cpf ?? null };
      (p.ficha ??= fichaVazia()).dependentes.push(novo);
      return criado(novo.id);
    },
    "PATCH /api/v1/dependentes/:id": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const a = naFicha(id!, (p) => p.ficha?.dependentes);
      if (!a) return naoEncontrado();
      Object.assign(a.x, (await req.json()) as DadosDependente);
      return perfil(a.p);
    },
    "DELETE /api/v1/dependentes/:id": (_req, { id }) => {
      if (!podeEditar) return proibido();
      const a = naFicha(id!, (p) => p.ficha?.dependentes);
      if (!a) return naoEncontrado();
      a.p.ficha!.dependentes = a.p.ficha!.dependentes.filter((c) => c.id !== id);
      return perfil(a.p);
    },
    "POST /api/v1/vinculos/:id/beneficios": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const a = acharVinculo(id!);
      if (!a) return naoEncontrado();
      const n = (await req.json()) as DadosBeneficio;
      if (!ate(n.inicio, n.fim)) return invalido("o fim precisa ser depois do início");
      const novo: Beneficio = { ...n, id: `bn-${++b.seq}`, fim: n.fim ?? null, versao: 1 };
      a.f.beneficios.push(novo);
      return criado(novo.id);
    },
    "PATCH /api/v1/beneficios/:id": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const a = doVinculo(id!, (f) => f.beneficios);
      if (!a) return naoEncontrado();
      const n = (await req.json()) as DadosBeneficio;
      if (n.versao !== a.x.versao) return conflito("registro_alterado", "o benefício mudou desde que você abriu");
      if (!ate(n.inicio, n.fim)) return invalido("o fim precisa ser depois do início");
      Object.assign(a.x, { ...n, fim: n.fim ?? null, versao: a.x.versao + 1 });
      return perfil(a.p);
    },
    "DELETE /api/v1/beneficios/:id": (_req, { id }) => {
      if (!podeEditar) return proibido();
      const a = vinculoDe(id!, (f) => f.beneficios);
      if (!a) return naoEncontrado();
      a.f.beneficios = a.f.beneficios.filter((x) => x.id !== id);
      return perfil(a.p);
    },
    "POST /api/v1/vinculos/:id/adicionais": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const a = acharVinculo(id!);
      if (!a) return naoEncontrado();
      const n = (await req.json()) as DadosAdicional;
      if (!ate(n.inicio, n.fim)) return invalido("o fim precisa ser depois do início");
      // Mudança: a linha aberta do mesmo tipo que começou antes fecha na data da nova; outra sobreposição é recusada.
      const aberta = a.f.adicionais.find((x) => x.tipo === n.tipo && x.fim == null && x.inicio < n.inicio);
      const outras = a.f.adicionais.filter((x) => x.tipo === n.tipo && x !== aberta);
      if (outras.some((x) => x.inicio < (n.fim ?? "9999-12-31") && n.inicio < (x.fim ?? "9999-12-31")))
        return conflito("adicional_sobreposto", "já há este adicional no período");
      if (aberta) Object.assign(aberta, { fim: n.inicio, versao: aberta.versao + 1 });
      const novo: Adicional = { id: `ad-${++b.seq}`, tipo: n.tipo, parametros: n.parametros ?? null, observacao: n.observacao ?? null, inicio: n.inicio, fim: n.fim ?? null, versao: 1 };
      a.f.adicionais.push(novo);
      return criado(novo.id);
    },
    "PATCH /api/v1/adicionais/:id": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const a = doVinculo(id!, (f) => f.adicionais);
      if (!a) return naoEncontrado();
      const n = (await req.json()) as DadosAdicional;
      if (n.versao !== a.x.versao) return conflito("registro_alterado", "o adicional mudou desde que você abriu");
      if (!ate(n.inicio, n.fim)) return invalido("o fim precisa ser depois do início");
      Object.assign(a.x, { parametros: n.parametros ?? null, observacao: n.observacao ?? null, inicio: n.inicio, fim: n.fim ?? null, versao: a.x.versao + 1 });
      return perfil(a.p);
    },
    "DELETE /api/v1/adicionais/:id": (_req, { id }) => {
      if (!podeEditar) return proibido();
      const a = vinculoDe(id!, (f) => f.adicionais);
      if (!a) return naoEncontrado();
      a.f.adicionais = a.f.adicionais.filter((x) => x.id !== id);
      return perfil(a.p);
    },
    "POST /api/v1/vinculos/:id/ocorrencias": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const a = acharVinculo(id!);
      if (!a) return naoEncontrado();
      const n = (await req.json()) as DadosOcorrencia;
      const t = b.tiposOcorrencia.find((x) => x.id === n.tipo_id && x.ativo);
      if (!t || !veClasse(vis, t.classe_sensibilidade)) return invalido("tipo de ocorrência inexistente");
      if (!ate(n.inicio, n.fim)) return invalido("o fim precisa ser depois do início");
      const nova: OcorrenciaInterna = {
        id: `oc-${++b.seq}`,
        tipo_id: t.id,
        inicio: n.inicio,
        fim: n.fim ?? null,
        observacao: n.observacao ?? null,
        ferias: t.efeito === "ferias" ? (n.ferias ?? null) : null,
        versao: 1,
      };
      a.f.ocorrencias.push(nova);
      return criado(nova.id);
    },
    "DELETE /api/v1/ocorrencias/:id": (_req, { id }) => {
      if (!podeEditar) return proibido();
      const a = vinculoDe(id!, (f) => f.ocorrencias);
      if (!a) return naoEncontrado();
      a.f.ocorrencias = a.f.ocorrencias.filter((o) => o.id !== id);
      return perfil(a.p);
    },
    "GET /api/v1/ocorrencia-tipos": () => json(200, b.tiposOcorrencia.map((t) => ({ ...t, em_uso: emUso.tipo(t.id) }))),
    // CEP falso: 12345-678 tem endereço; 99999-999 não existe; 88888-888 simula o ViaCEP fora do ar.
    "GET /api/v1/cep/:cep": (_req, { cep }) => {
      const d = (cep ?? "").replace(/\D/g, "");
      if (d.length !== 8) return json(422, { erro: "cep_invalido", mensagem: "CEP inválido." });
      if (d === "99999999") return json(404, { erro: "cep_nao_encontrado", mensagem: "CEP não encontrado." });
      if (d === "88888888") return json(503, { erro: "cep_indisponivel", mensagem: "A busca de CEP não respondeu. Preencha à mão." });
      if (d !== "12345678") return json(404, { erro: "cep_nao_encontrado", mensagem: "CEP não encontrado." });
      return json(200, { cep: d, logradouro: "Rua Fictícia", complemento: null, bairro: "Bairro Exemplo", cidade: "Santos", uf: "SP", codigo_ibge: "3548500" });
    },
    "GET /api/v1/municipios": (req) => {
      const u = new URL(req.url, "http://x");
      const uf = u.searchParams.get("uf") ?? "";
      if (!/^[A-Z]{2}$/.test(uf)) return json(422, { erro: "uf_desconhecida", mensagem: "UF desconhecida" });
      return json(200, buscarMunicipiosFalso(uf, u.searchParams.get("q") ?? ""));
    },
    "GET /api/v1/documento-categorias": () => json(200, b.categorias.map((c) => ({ ...c, em_uso: emUso.categoria(c.id) }))),
    "GET /api/v1/pessoas/:id/documentos": (req, { id }) => {
      const p = achar(id!);
      if (!p) return naoEncontrado();
      const lixeira = new URL(req.url).searchParams.get("lixeira") === "true";
      return json(
        200,
        documentosVisiveis(p, papel, lixeira).sort((x, y) => (y.data_referencia ?? "").localeCompare(x.data_referencia ?? "")),
      );
    },
    "POST /api/v1/arquivos": async (req) => {
      if (!podeEditar) return proibido();
      const bytes = new Uint8Array(await req.arrayBuffer());
      const comeca = (...x: number[]) => x.every((n, i) => bytes[i] === n);
      const texto = (de: number, ate: number) => String.fromCharCode(...bytes.slice(de, ate));
      // Bytes mágicos, como o servidor (ADR 0003).
      const mime = comeca(0x25, 0x50, 0x44, 0x46)
        ? "application/pdf"
        : comeca(0xff, 0xd8, 0xff)
          ? "image/jpeg"
          : comeca(0x89, 0x50, 0x4e, 0x47)
            ? "image/png"
            : texto(0, 4) === "RIFF" && texto(8, 12) === "WEBP"
              ? "image/webp"
              : comeca(0x50, 0x4b, 0x03, 0x04)
                ? "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                : null;
      if (!mime) return json(422, { erro: "formato_nao_aceito", mensagem: "formato não aceito: use PDF, JPEG, PNG, WebP ou DOCX" });
      const sha256 = `ficticio${String(++b.seq).padStart(56, "0")}`;
      b.arquivos[sha256] = { mime, tamanho: bytes.length, nome: null };
      return json(201, { sha256, mime, tamanho: bytes.length });
    },
    "POST /api/v1/pessoas/:id/documentos": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const p = achar(id!);
      if (!p) return naoEncontrado();
      const n = (await req.json()) as NovoDocumento;
      const arquivo = b.arquivos[n.arquivo_sha256];
      if (!arquivo) return conflito("arquivo_nao_enviado", "envie o arquivo antes de registrar o documento");
      const cat = b.categorias.find((c) => c.id === n.categoria_id && c.ativa);
      if (!cat) return invalido("categoria inexistente");
      if (!n.titulo?.trim()) return invalido("informe o título");
      if (cat.exige_validade && !n.valido_ate) return invalido("esta categoria exige a validade");
      const doc = novoDocumento(
        b,
        `doc-${++b.seq}`,
        { titulo: n.titulo.trim(), categoria_id: cat.id, data_referencia: n.data_referencia ?? null, valido_ate: n.valido_ate ?? null, observacao: n.observacao ?? null },
        { ...arquivo, nome: n.nome_original ?? null },
        new Date().toISOString(),
        usuario,
        b.hoje,
      );
      (p.ficha ??= fichaVazia()).documentos.push(doc);
      return criado(doc.id);
    },
    "POST /api/v1/documentos/:id/lixeira": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const a = naFicha(id!, (p) => p.ficha?.documentos);
      if (!a) return naoEncontrado();
      const { versao } = (await req.json()) as { versao: number };
      if (versao !== a.x.versao) return conflito("registro_alterado", "o documento mudou desde que você abriu");
      if (a.x.estado === "lixeira") return conflito("documento_na_lixeira", "o documento já está na lixeira");
      Object.assign(a.x, { estado: "lixeira", lixeira_em: new Date().toISOString(), versao: a.x.versao + 1 });
      return json(200, a.x);
    },
    // Como o servidor (D35): pela ordem (sem ordem por último), depois pelo nome; com o nome do responsável.
    "GET /api/v1/departamentos": () =>
      json(
        200,
        [...b.departamentos]
          .sort((x, y) => (x.ordem ?? 1e9) - (y.ordem ?? 1e9) || x.nome.localeCompare(y.nome, "pt-BR"))
          .map((d) => ({ ...d, responsavel_nome: nomeResponsavel(d.responsavel_pessoa_id), em_uso: emUso.departamento(d.id) })),
      ),
    "POST /api/v1/departamentos": async (req) => {
      if (!direcao) return proibido();
      const { nome, ordem, responsavel_pessoa_id } = (await req.json()) as { nome: string; ordem?: number | null; responsavel_pessoa_id?: string | null };
      if (!nome?.trim()) return invalido("informe o nome");
      if (!nomeLivre(b.departamentos, nome.trim())) return conflito("departamento_existente", "já existe um departamento com este nome");
      const d = { id: `d-${++b.seq}`, nome: nome.trim(), ativo: true, ordem: ordem ?? null, responsavel_pessoa_id: responsavel_pessoa_id ?? null };
      b.departamentos.push(d);
      return json(201, { ...d, responsavel_nome: nomeResponsavel(d.responsavel_pessoa_id), em_uso: 0 });
    },
    "PATCH /api/v1/departamentos/:id": async (req, { id }) => {
      if (!direcao) return proibido();
      const d = b.departamentos.find((x) => x.id === id);
      if (!d) return naoEncontrado();
      const n = (await req.json()) as { nome?: string | null; ativo?: boolean | null; ordem?: number | null; responsavel_pessoa_id?: string | null };
      if (n.nome != null && !nomeLivre(b.departamentos, n.nome.trim(), d.id)) return conflito("departamento_existente", "já existe um departamento com este nome");
      if (n.nome != null) d.nome = n.nome.trim();
      if (n.ativo != null) d.ativo = n.ativo;
      // Ausente mantém; -1 e texto vazio apagam.
      if (n.ordem != null) d.ordem = n.ordem === -1 ? null : n.ordem;
      if (n.responsavel_pessoa_id != null) d.responsavel_pessoa_id = n.responsavel_pessoa_id || null;
      return json(200, { ...d, responsavel_nome: nomeResponsavel(d.responsavel_pessoa_id), em_uso: emUso.departamento(d.id) });
    },
    "GET /api/v1/sindicatos": () => json(200, b.sindicatos.map((s) => ({ ...s, em_uso: emUso.sindicato(s.id) }))),
    "POST /api/v1/sindicatos": async (req) => {
      if (!direcao) return proibido();
      const { nome, cnpj } = (await req.json()) as { nome: string; cnpj?: string | null };
      if (!nome?.trim()) return invalido("informe o nome");
      if (!nomeLivre(b.sindicatos, nome.trim())) return conflito("sindicato_existente", "já existe um sindicato com este nome");
      const s = { id: `s-${++b.seq}`, nome: nome.trim(), cnpj: cnpj?.replace(/\D/g, "") || null, ativo: true };
      b.sindicatos.push(s);
      return json(201, { ...s, em_uso: 0 });
    },
    "PATCH /api/v1/sindicatos/:id": async (req, { id }) => {
      if (!direcao) return proibido();
      const s = b.sindicatos.find((x) => x.id === id);
      if (!s) return naoEncontrado();
      const n = (await req.json()) as { nome?: string | null; cnpj?: string | null; ativo?: boolean | null };
      if (n.nome != null && !nomeLivre(b.sindicatos, n.nome.trim(), s.id)) return conflito("sindicato_existente", "já existe um sindicato com este nome");
      if (n.nome != null) s.nome = n.nome.trim();
      if (n.cnpj !== undefined) s.cnpj = n.cnpj?.replace(/\D/g, "") || null;
      if (n.ativo != null) s.ativo = n.ativo;
      return json(200, { ...s, em_uso: emUso.sindicato(s.id) });
    },
  };
}
