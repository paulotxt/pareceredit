import "i18next";

import type { defaultNS, resources } from "./index";

// Makes `t("...")` reject keys that do not exist in pt-BR.json.
declare module "i18next" {
  interface CustomTypeOptions {
    defaultNS: typeof defaultNS;
    resources: (typeof resources)["pt-BR"];
  }
}
