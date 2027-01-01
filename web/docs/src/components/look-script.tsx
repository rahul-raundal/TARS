import {LOOKS, LOOK_KEY} from "@/lib/looks";

const SCRIPT = `try{const look=localStorage.getItem("${LOOK_KEY}");document.documentElement.dataset.look=${JSON.stringify(LOOKS.map(({id}) => id))}.includes(look)?look:"classic"}catch{document.documentElement.dataset.look="classic"}`;

/** Sets the chosen look before the page is painted, so it never flashes. */
export function LookScript() {
    return <script dangerouslySetInnerHTML={{__html: SCRIPT}} />;
}
