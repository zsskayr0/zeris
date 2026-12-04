import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

// O jsdom não implementa rolagem; a restauração de rolagem do roteador chama scrollTo.
if (typeof window !== "undefined") window.scrollTo = (() => {}) as typeof window.scrollTo;
