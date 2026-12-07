import { useParams } from "@tanstack/react-router";

/** Perfil da pessoa (ZERIS-FRONTEND §3.3). */
export function TelaPessoa() {
  const { id } = useParams({ strict: false }) as { id: string };
  return <h1 className="text-3xl font-bold tracking-tight">{id}</h1>;
}
