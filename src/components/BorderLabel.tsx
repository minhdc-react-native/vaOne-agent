import type { ReactNode } from "react";

/** Label đè lên mép trên của ô nhập; phần tử cha cần `group relative`. */
export function BorderLabel({ htmlFor, required, children }: { htmlFor?: string; required?: boolean; children: ReactNode }) {
    const Tag = htmlFor ? "label" : "span";
    return (
        <Tag
            htmlFor={htmlFor}
            className="absolute -top-1.5 left-2 z-10 flex max-w-[calc(100%-1rem)] items-center gap-1 whitespace-nowrap bg-white px-1 text-[11px] leading-3 font-medium text-gray-600 group-focus-within:text-(--primary)"
        >
            {children}
            {required && <span className="text-red-500">*</span>}
        </Tag>
    );
}
