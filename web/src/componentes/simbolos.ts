import { Bird, Cat, Coffee, Dog, Flower2, Heart, Leaf, Moon, Music, Star, Sun, Zap } from "lucide-react";

/** Símbolos que a pessoa pode usar no avatar no lugar das iniciais (id estável, guardado no perfil). */
export const SIMBOLOS = [
  { id: "flor", nome: "Flor", Icone: Flower2 },
  { id: "folha", nome: "Folha", Icone: Leaf },
  { id: "sol", nome: "Sol", Icone: Sun },
  { id: "lua", nome: "Lua", Icone: Moon },
  { id: "estrela", nome: "Estrela", Icone: Star },
  { id: "coracao", nome: "Coração", Icone: Heart },
  { id: "cafe", nome: "Café", Icone: Coffee },
  { id: "musica", nome: "Música", Icone: Music },
  { id: "raio", nome: "Raio", Icone: Zap },
  { id: "passaro", nome: "Pássaro", Icone: Bird },
  { id: "gato", nome: "Gato", Icone: Cat },
  { id: "cao", nome: "Cão", Icone: Dog },
] as const;
