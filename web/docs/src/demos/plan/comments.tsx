"use client";

import {ArrowUturnCcwLeft, Check, Comment as CommentIcon, FaceSmile, Plus} from "@gravity-ui/icons";
import {useState} from "react";

import {DemoButton} from "@/demos/demo-button";
import {useMoreMenu} from "@/notes/more-menu";

interface Comment {
    readonly id: string;
    readonly isEdited: boolean;
    readonly reactions: readonly string[];
    readonly text: string;
}

interface Thread {
    readonly comments: readonly Comment[];
    readonly id: string;
    readonly isOpen: boolean;
    /** The words that it is about. Empty if it is about the whole note. */
    readonly quote?: string;
}

const START: readonly Thread[] = [
    {
        comments: [
            {
                id: "tent",
                isEdited: false,
                reactions: ["👍"],
                text: "Check the weather first. We may not need it.",
            },
        ],
        id: "first",
        isOpen: true,
        quote: "a small tent",
    },
];
const EMOJIS = ["👍", "❤️", "🎉", "👀", "✅"];

const makeComment = (text: string): Comment => ({
    id: crypto.randomUUID(),
    isEdited: false,
    reactions: [],
    text,
});

/** A note with comments beside it. */
export function CommentsDemo() {
    const [threads, setThreads] = useState(START);
    const [isShown, setIsShown] = useState(true);
    const [isOpenShown, setIsOpenShown] = useState(true);
    /** The thread that gets a reply, or `new`. */
    const [writing, setWriting] = useState<string>();

    const open = threads.filter(({isOpen}) => isOpen);
    const shown = threads.filter(({isOpen}) => isOpen === isOpenShown);
    const quotes = open.flatMap(({quote}) => quote ?? []);
    const change = (id: string, with_: (thread: Thread) => Thread) =>
        setThreads(
            threads
                .map((thread) => (thread.id === id ? with_(thread) : thread))
                .filter(({comments}) => comments.length > 0),
        );

    return (
        <div className="tars-paper p-3! text-[13px]">
            <div className="flex justify-end">
                <DemoButton
                    aria-expanded={isShown}
                    aria-label="Show or hide comments"
                    title="Show or hide comments"
                    onClick={() => setIsShown(!isShown)}
                >
                    <CommentIcon aria-hidden /> {open.length > 0 ? open.length : null}
                </DemoButton>
            </div>
            <div className="grid gap-4 md:grid-cols-[1fr_250px]">
                <div className="px-2 text-[15px]">
                    <p className="tars-heading text-2xl">Packing list</p>
                    <p className="pt-2 leading-7">
                        Passport, charger and a rain jacket. Also{" "}
                        {quotes.includes("a small tent") ? (
                            <button
                                className="cursor-pointer border-b-2 border-(--tint-yellow) bg-[color-mix(in_oklab,var(--tint-yellow)_22%,transparent)]"
                                type="button"
                                onClick={() => {
                                    setIsShown(true);
                                    setIsOpenShown(true);
                                }}
                            >
                                a small tent
                            </button>
                        ) : (
                            "a small tent"
                        )}{" "}
                        for the last night.
                    </p>
                </div>
                {isShown ? (
                    <div
                        aria-label="Comments"
                        className="min-h-72 border-(--tars-line) md:border-s md:ps-3"
                        role="group"
                    >
                        <div className="flex items-center gap-1 pb-2">
                            <p className="flex-1 font-semibold">Comments</p>
                            <DemoButton
                                aria-pressed={isOpenShown}
                                onClick={() => setIsOpenShown(true)}
                            >
                                Open
                            </DemoButton>
                            <DemoButton
                                aria-pressed={!isOpenShown}
                                onClick={() => setIsOpenShown(false)}
                            >
                                Resolved
                            </DemoButton>
                        </div>
                        {shown.map((thread) => (
                            <div
                                key={thread.id}
                                className="mb-2 rounded-(--tars-radius) border border-(--tars-line) p-2"
                            >
                                <div className="flex items-center gap-1">
                                    <p
                                        className={
                                            thread.quote === undefined
                                                ? "flex-1 text-(--tars-faint)"
                                                : "flex-1 truncate border-s-2 border-(--tint-yellow) ps-2 text-(--tars-faint)"
                                        }
                                    >
                                        {thread.quote ?? "This page"}
                                    </p>
                                    <DemoButton
                                        onClick={() =>
                                            change(thread.id, (thread) => ({
                                                ...thread,
                                                isOpen: !thread.isOpen,
                                            }))
                                        }
                                    >
                                        {thread.isOpen ? (
                                            <Check aria-hidden />
                                        ) : (
                                            <ArrowUturnCcwLeft aria-hidden />
                                        )}
                                        {thread.isOpen ? "Resolve" : "Reopen"}
                                    </DemoButton>
                                </div>
                                {thread.comments.map((comment) => (
                                    <CommentRow
                                        key={comment.id}
                                        comment={comment}
                                        onChange={(changed) =>
                                            change(thread.id, ({comments, ...thread}) => ({
                                                ...thread,
                                                comments: comments.flatMap((other) =>
                                                    other.id === comment.id
                                                        ? (changed ?? [])
                                                        : other,
                                                ),
                                            }))
                                        }
                                    />
                                ))}
                                {!thread.isOpen ? null : writing === thread.id ? (
                                    <Writer
                                        onClose={() => setWriting(undefined)}
                                        onSave={(text) =>
                                            change(thread.id, (thread) => ({
                                                ...thread,
                                                comments: [...thread.comments, makeComment(text)],
                                            }))
                                        }
                                    />
                                ) : (
                                    <button
                                        className="cursor-pointer pt-1 text-(--tars-faint) hover:underline"
                                        type="button"
                                        onClick={() => setWriting(thread.id)}
                                    >
                                        Reply…
                                    </button>
                                )}
                            </div>
                        ))}
                        {shown.length === 0 && writing !== "new" ? (
                            <p className="py-3 text-center text-(--tars-faint)">
                                {isOpenShown ? "No open comments" : "No resolved comments"}
                            </p>
                        ) : null}
                        {!isOpenShown ? null : writing === "new" ? (
                            <Writer
                                onClose={() => setWriting(undefined)}
                                onSave={(text) =>
                                    setThreads([
                                        ...threads,
                                        {
                                            comments: [makeComment(text)],
                                            id: crypto.randomUUID(),
                                            isOpen: true,
                                        },
                                    ])
                                }
                            />
                        ) : (
                            <DemoButton onClick={() => setWriting("new")}>
                                <Plus aria-hidden /> Comment on this page
                            </DemoButton>
                        )}
                    </div>
                ) : null}
            </div>
        </div>
    );
}

interface CommentRowProps {
    comment: Comment;
    /** Gets nothing when the comment is deleted. */
    onChange: (comment: Comment | undefined) => void;
}

function CommentRow({comment, onChange}: CommentRowProps) {
    const [isEditing, setIsEditing] = useState(false);
    const [isReacting, setIsReacting] = useState(false);
    const {menu} = useMoreMenu("More", [
        {label: "Edit", run: () => setIsEditing(true)},
        {label: "Delete", run: () => onChange(undefined)},
    ]);
    const react = (emoji: string) =>
        onChange({
            ...comment,
            reactions: comment.reactions.includes(emoji)
                ? comment.reactions.filter((other) => other !== emoji)
                : [...comment.reactions, emoji],
        });

    if (isEditing) {
        return (
            <Writer
                start={comment.text}
                onClose={() => setIsEditing(false)}
                onSave={(text) => onChange({...comment, isEdited: true, text})}
            />
        );
    }

    return (
        <div className="pt-1">
            <div className="flex items-center gap-1 text-xs text-(--tars-faint)">
                <p className="flex-1">1 Jan 2027{comment.isEdited ? " (edited)" : ""}</p>
                <DemoButton
                    aria-expanded={isReacting}
                    aria-label="Add a reaction"
                    title="Add a reaction"
                    onClick={() => setIsReacting(!isReacting)}
                >
                    <FaceSmile />
                </DemoButton>
                {menu}
            </div>
            <p className="break-words">{comment.text}</p>
            <div className="flex flex-wrap gap-1 pt-1">
                {comment.reactions.map((emoji) => (
                    <button
                        key={emoji}
                        aria-label={`Remove ${emoji}`}
                        className="cursor-pointer rounded-full border border-(--tars-line) px-1.5 text-xs leading-5 hover:bg-(--tars-hover)"
                        type="button"
                        onClick={() => react(emoji)}
                    >
                        {emoji}
                    </button>
                ))}
                {isReacting
                    ? EMOJIS.filter((emoji) => !comment.reactions.includes(emoji)).map((emoji) => (
                          <DemoButton
                              key={emoji}
                              aria-label={`React with ${emoji}`}
                              onClick={() => {
                                  react(emoji);
                                  setIsReacting(false);
                              }}
                          >
                              {emoji}
                          </DemoButton>
                      ))
                    : null}
            </div>
        </div>
    );
}

interface WriterProps {
    onClose: () => void;
    onSave: (text: string) => void;
    start?: string;
}

function Writer({onClose, onSave, start = ""}: WriterProps) {
    const [text, setText] = useState(start);
    const save = () => {
        if (text.trim() !== "") onSave(text.trim());
        onClose();
    };

    return (
        <form
            className="pt-1"
            onKeyDown={(event) => {
                if (event.key === "Escape") onClose();
            }}
            onSubmit={(event) => {
                event.preventDefault();
                save();
            }}
        >
            <input
                // It opens by a click on the line that it replaces.

                autoFocus
                aria-label="Comment"
                className="db-field"
                maxLength={140}
                placeholder="Add a comment"
                value={text}
                onChange={({target}) => setText(target.value)}
            />
            <div className="flex justify-end gap-1 pt-1">
                <DemoButton onClick={onClose}>Cancel</DemoButton>
                <DemoButton
                    className="bg-(--tars-button) text-(--tars-on-button) hover:bg-(--tars-button) hover:opacity-85"
                    type="submit"
                >
                    Save
                </DemoButton>
            </div>
        </form>
    );
}
