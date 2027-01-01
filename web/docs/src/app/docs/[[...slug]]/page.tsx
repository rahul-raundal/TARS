import type {Metadata} from "next";

import {createRelativeLink} from "fumadocs-ui/mdx";
import {notFound} from "next/navigation";

import {CATALOG} from "@/components/gallery/catalog";
import {DocsPage} from "@/components/shell/docs-page";
import {source} from "@/lib/source";
import {mdxComponents} from "@/mdx-components";

interface PageProps {
    params: Promise<{slug?: string[]}>;
}

async function findPage(params: PageProps["params"]) {
    return source.getPage((await params).slug) ?? notFound();
}

export default async function Page({params}: PageProps) {
    const page = await findPage(params);
    const {body: Content, description, title} = page.data;
    // The headings of the gallery are not in its text.
    const toc =
        page.url === "/docs/blocks"
            ? CATALOG.map(({id, title}) => ({depth: 2, title, url: `#${id}`}))
            : page.data.toc;

    return (
        <DocsPage description={description} title={title} toc={toc}>
            <Content components={{...mdxComponents, a: createRelativeLink(source, page)}} />
        </DocsPage>
    );
}

export function generateStaticParams() {
    return source.generateParams();
}

export async function generateMetadata({params}: PageProps): Promise<Metadata> {
    const {description, title} = (await findPage(params)).data;

    return {description, title};
}
