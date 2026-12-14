-- D40: o extra lançado tem um turno, Dia (07–19) ou Noite (19–07). Sem turno conta como Dia.
-- O extra de Noite soma o noturno na rubrica 25 do pacote Onvio.
ALTER TABLE ocorrencia_extra ADD COLUMN turno TEXT CHECK (turno IS NULL OR turno IN ('D', 'N'));
