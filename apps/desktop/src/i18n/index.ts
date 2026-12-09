import i18n from "i18next";
import { initReactI18next } from "react-i18next";

import ptBR from "./locales/pt-BR.json";

export const defaultNS = "translation";
export const resources = { "pt-BR": { [defaultNS]: ptBR } } as const;

void i18n.use(initReactI18next).init({
  resources,
  lng: "pt-BR",
  fallbackLng: "pt-BR",
  defaultNS,
  interpolation: { escapeValue: false },
});

export default i18n;
