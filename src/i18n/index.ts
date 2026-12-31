import { en } from "./en";
import { zh, type Dict } from "./zh";
import type { Lang } from "../types";

export function getDict(lang: Lang): Dict {
  return lang === "en" ? en : zh;
}

export type { Dict };
