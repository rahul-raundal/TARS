import type {MDXComponents} from "mdx/types";

import {Step, Steps} from "fumadocs-ui/components/steps";
import defaults from "fumadocs-ui/mdx";

import {AddBlock} from "@/components/add-block";
import {Demo} from "@/components/demo/demo";
import {BlockGallery} from "@/components/gallery/block-gallery";
import {Keys} from "@/components/keys";
import {LookPicker} from "@/components/look-picker";
import {ShortcutList} from "@/components/shortcut-list";

/** What pages can use besides Markdown. */
export const mdxComponents: MDXComponents = {
    ...defaults,
    AddBlock,
    BlockGallery,
    Demo,
    Keys,
    LookPicker,
    ShortcutList,
    Step,
    Steps,
};
