import { type ClassValue, clsx } from "clsx";
import { extendTailwindMerge } from "tailwind-merge";

// A escala tipográfica é própria (text-sm … text-2xl); o merge precisa saber que são tamanhos,
// e não cores, para não descartar `text-texto` ao lado de `text-sm`.
const mesclar = extendTailwindMerge({
  extend: { classGroups: { "font-size": [{ text: ["sm", "base", "lg", "xl", "2xl"] }] } },
});

export function cn(...classes: ClassValue[]): string {
  return mesclar(clsx(classes));
}
