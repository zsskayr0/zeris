// TEMPORÁRIO (D51): tipos do contrato anterior da importação, só para a tela antiga continuar
// compilando até ser refeita sobre `/importacoes/ocorrencias`. Apagar junto com ela.
export interface components {
    schemas: {
        ImportacaoVista: {
            /** @description Linhas lidas por aba. */
            abas: components["schemas"]["ContagemAba"][];
            aplicado_em?: string | null;
            aplicado_por?: string | null;
            arquivo_sha256: string;
            criado_em: string;
            /** @description Nome de quem enviou. */
            criado_por?: string | null;
            estado: components["schemas"]["EstadoImportacao"];
            /** @description Hipóteses que a Direção confirma ao aplicar. */
            hipoteses: string[];
            id: string;
            linhas: components["schemas"]["LinhaImportada"][];
            nome_arquivo?: string | null;
            nomes: components["schemas"]["NomeImportado"][];
            pago_sem_data?: boolean | null;
            /** @description Quantas decisões faltam, por motivo. */
            pendencias: components["schemas"]["Pendencias"];
            periodo?: components["schemas"]["Periodo"] | null;
            /** @description Sem pendências e ainda não aplicado. */
            pode_aplicar: boolean;
            /** @description Novas (ou importadas, depois de aplicar) por competência da data do evento. */
            por_competencia: components["schemas"]["ContagemCompetencia"][];
            por_tipo: components["schemas"]["ContagemTipo"][];
            resumo: components["schemas"]["ResumoImportacao"];
            /** Format: int64 */
            versao: number;
        };
        ImportacaoResumida: {
            aplicado_em?: string | null;
            criado_em: string;
            criado_por?: string | null;
            estado: components["schemas"]["EstadoImportacao"];
            id: string;
            /** Format: int64 */
            linhas: number;
            nome_arquivo?: string | null;
        };
        LinhaImportada: {
            aba: string;
            data?: string | null;
            decisao?: components["schemas"]["DecisaoLinha"] | null;
            /** @description Duplicata exata de outra linha do arquivo (por padrão, ignorada). */
            duplicata: boolean;
            equipe?: string | null;
            /**
             * Format: int64
             * @description Linha na planilha (1 = primeira).
             */
            linha: number;
            /** @description Texto curto do porquê (erro de leitura, sem vínculo, duplicata…). */
            motivo?: string | null;
            /** Format: int64 */
            n: number;
            nome?: string | null;
            nome_busca?: string | null;
            ocorrencia_id?: string | null;
            pago?: boolean | null;
            pendencia?: components["schemas"]["PendenciaLinha"] | null;
            situacao: components["schemas"]["SituacaoLinha"];
            tipo_id?: string | null;
            tipo_legado?: string | null;
            tipo_nome?: string | null;
        };
        NomeImportado: {
            decisao?: components["schemas"]["DecisaoNome"] | null;
            linhas: number;
            nome: string;
            nome_busca: string;
            pessoa?: components["schemas"]["PessoaRef"] | null;
            primeira_data?: string | null;
            situacao: components["schemas"]["SituacaoNome"];
            /** @description Pessoas parecidas (nome com partes em comum), para escolher. */
            sugestoes: components["schemas"]["PessoaRef"][];
        };
        DecisaoNome: {
            acao: components["schemas"]["AcaoNome"];
            /** @description `nome_busca` do nome, como a prévia devolve. */
            nome_busca: string;
            pessoa_id?: string | null;
            pix_chave?: string | null;
            telefone?: string | null;
        };
        PedidoDecisoes: {
            linhas?: components["schemas"]["DecisaoDeLinha"][];
            nomes?: components["schemas"]["DecisaoNome"][];
            /** @description Nomes cuja decisão volta ao automático. */
            nomes_desfeitos?: string[];
            /**
             * Format: int64
             * @description `versao` da importação que a tela leu.
             */
            versao: number;
        };
        DecisaoDeLinha: {
            acao?: components["schemas"]["DecisaoLinha"] | null;
            /** Format: int64 */
            n: number;
            /** @description Tipo escolhido para linha sem tipo (ou para trocar o mapeado). */
            tipo_id?: string | null;
        };
        PedidoAplicar: {
            /**
             * @description Obrigatório quando há extras com "Pago" = 1: `true` grava "pago, sem data"; `false` importa
             *     o extra sem a informação de pagamento (D34, HIPÓTESE).
             */
            pago_sem_data?: boolean | null;
            /** Format: int64 */
            versao: number;
        };
        ContagemAba: {
            linhas: number;
            nome: string;
        };
        /** @enum {string} */
        EstadoImportacao: "analisado" | "aplicado" | "cancelado";
        /** @description Linhas pendentes por motivo; `nomes` conta nomes (não linhas) ainda sem decisão. */
        Pendencias: {
            nomes: number;
            pessoa_ambigua: number;
            sem_pessoa: number;
            sem_tipo: number;
            sem_vinculo: number;
        };
        Periodo: {
            fim: string;
            inicio: string;
        };
        ContagemCompetencia: {
            /** @description `AAAA-MM`. */
            competencia: string;
            novas: number;
        };
        ContagemTipo: {
            iguais: number;
            novas: number;
            tipo_legado?: string | null;
            tipo_nome?: string | null;
        };
        ResumoImportacao: {
            erros: number;
            /** @description Pessoas externas que a aplicação vai criar. */
            externos_a_criar: number;
            ignoradas: number;
            iguais: number;
            importadas: number;
            novas: number;
            /** @description Extras com "Pago" = 1 entre as novas: a hipótese (pago, sem data) precisa de confirmação. */
            pago_sem_data: number;
            pendentes: number;
            total: number;
        };
        /** @enum {string} */
        DecisaoLinha: "importar" | "ignorar";
        /** @enum {string} */
        PendenciaLinha: "sem_pessoa" | "pessoa_ambigua" | "sem_tipo" | "sem_vinculo";
        /** @enum {string} */
        SituacaoLinha: "nova" | "igual" | "ignorada" | "pendente" | "erro" | "importada";
        PessoaRef: {
            id: string;
            nome: string;
        };
        /** @enum {string} */
        SituacaoNome: "reconhecido" | "decidido" | "sem_correspondencia" | "ambiguo";
        /** @enum {string} */
        AcaoNome: "pessoa" | "externo" | "ignorar";
    };
}
