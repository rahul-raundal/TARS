import {loader} from "fumadocs-core/source";

import {docs} from "@/.source/server";

import {pageIcon} from "./page-icon";

/** Every page in `content/docs`. */
export const source = loader({
    baseUrl: "/docs",
    icon: pageIcon,
    source: docs.toFumadocsSource(),
});
