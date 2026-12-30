
import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import {
    Copy,
    Check,
    Braces,
    CodeXml,
    FileText,
    TriangleAlert,
    type LucideIcon,
} from "lucide-react";
// Dùng bản PrismLight và chỉ đăng ký JSON/XML. Bản `Prism` đầy đủ kéo ~300 ngôn ngữ (~580KB).
// Import thẳng prism-light: import từ root package kéo theo toàn bộ ~300 ngôn ngữ
// (highlight.js + prism) vào bước optimize của Vite.
import SyntaxHighlighter from "react-syntax-highlighter/dist/esm/prism-light";
import json from "react-syntax-highlighter/dist/esm/languages/prism/json";
import markup from "react-syntax-highlighter/dist/esm/languages/prism/markup";
import { oneLight } from "react-syntax-highlighter/dist/esm/styles/prism";

SyntaxHighlighter.registerLanguage("json", json);
SyntaxHighlighter.registerLanguage("xml", markup);
import { ISyncInvoice, syncInvoiceService } from "../service/syncInvoicesService";
import { InvoicePreview, type IInvoice } from "./InvoicePreview";
import clsx from "clsx";
import Button from "../components/Button";
import StatusBadge from "../components/StatusBadge";
import { formatDate } from "../api/services/tct.service";
import { formatNumber } from "../lib/utils";
import { mapInvoiceStatus, mapInvoiceStyle, mapInvoiceType, mapStatus, mapStatusLabel } from "./invoiceLabels";

import { getInvoiceItemDecimals, parseInvoiceXml } from "./parseInvoiceXml";
import { parseInvoiceJson } from "./parseInvoiceJson";
import { imageUrlToBase64 } from "../api/services/image.service";
import { generatePdf } from "../api/pdf";
import { convertFileSrc } from "@tauri-apps/api/core";
import { IPdfProgress } from "../pages/PreviewReport";
import { listen } from "@tauri-apps/api/event";

type DataTab = "view" | "json" | "xml";

const TABS: { id: DataTab; label: string; icon: LucideIcon }[] = [
    { id: "view", label: "Hóa đơn", icon: FileText },
    { id: "xml", label: "XML", icon: CodeXml },
    { id: "json", label: "JSON", icon: Braces },
];

function Section({ title, children }: { title: string; children: ReactNode }) {
    return (
        <section className="space-y-1 px-3 py-2.5">
            <h4 className="text-xs font-medium text-muted-foreground">{title}</h4>
            {children}
        </section>
    );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
    return (
        <div className="flex items-center justify-between gap-3">
            <span className="shrink-0 text-muted-foreground">{label}</span>
            <span className="min-w-0 truncate text-right font-medium tabular-nums">{children}</span>
        </div>
    );
}

function Party({ title, name, taxCode }: { title: string; name?: string; taxCode?: string }) {
    return (
        <Section title={title}>
            <div className="line-clamp-3 font-semibold" title={name}>{name || "—"}</div>
            {taxCode && <div className="text-muted-foreground tabular-nums">MST {taxCode}</div>}
        </Section>
    );
}

function Notice({ icon: Icon, title, text, action }: { icon: LucideIcon; title: string; text?: string | null; action?: ReactNode }) {
    return (
        <div className="flex h-full flex-col items-center justify-center gap-2 px-6 text-center">
            <Icon size={28} className="text-muted-foreground" />
            <div className="font-semibold">{title}</div>
            {text && <p className="max-w-100 break-words text-muted-foreground">{text}</p>}
            {action}
        </div>
    );
}

/** Tóm tắt hóa đơn: số tiền, hai bên mua bán và trạng thái xử lý. */
function InvoiceSummary({ invoice, detail }: { invoice: ISyncInvoice; detail: IInvoice | null }) {
    // Chưa có XML thì lấy tên hai bên từ dữ liệu danh sách của cơ quan thuế.
    const raw = useMemo(() => {
        try {
            return JSON.parse(invoice.invoice) ?? {};
        } catch {
            return {};
        }
    }, [invoice.invoice]);
    const money = (value: number | null) => formatNumber(value, (invoice.tgia ?? 1) !== 1 ? 2 : 0) || "—";
    const errors = [invoice.detail_error, invoice.upload_error].filter(Boolean);

    return (
        <aside className="w-60 shrink-0 divide-y divide-border overflow-y-auto border-r border-border">
            <div className="space-y-1.5 px-3 py-2.5">
                <div>
                    <div className="text-xs text-muted-foreground">Tổng thanh toán</div>
                    <div className="text-xl font-semibold tabular-nums">
                        {money(invoice.tgtttbso)} <span className="text-sm font-medium text-muted-foreground">{invoice.dvtte}</span>
                    </div>
                </div>
                <Row label="Tiền hàng">{money(invoice.tgtcthue)}</Row>
                <Row label="Tiền thuế">{money(invoice.tgtthue)}</Row>
            </div>

            <Section title="Thông tin hóa đơn">
                <Row label="Ngày lập">{formatDate(invoice.invoice_date)}</Row>
                <Row label="Mẫu số">{invoice.khmshdon ?? "—"}</Row>
                <Row label="Phân loại">{mapInvoiceType[invoice.invoice_type] ?? "—"}</Row>
                {invoice.tthai != null && mapInvoiceStatus[invoice.tthai] && (
                    <StatusBadge variant="text" type={mapInvoiceStyle[invoice.tthai]} label={mapInvoiceStatus[invoice.tthai]} />
                )}
            </Section>

            <Party title="Người bán" name={detail?.seller.name || raw.nbten} taxCode={detail?.seller.taxCode || raw.nbmst} />
            <Party title="Người mua" name={detail?.buyer.name || raw.nmten || raw.nmtnmua} taxCode={detail?.buyer.taxCode || raw.nmmst} />

            <Section title="Xử lý">
                <Row label="Dữ liệu"><StatusBadge type={mapStatus[invoice.detail_status]} label={mapStatusLabel[invoice.detail_status]} /></Row>
                <Row label="Đồng bộ"><StatusBadge type={mapStatus[invoice.upload_status]} label={mapStatusLabel[invoice.upload_status]} /></Row>
                {errors.map((error) => (
                    <p key={error} className="rounded-md bg-warning-soft px-2 py-1.5 text-xs break-words text-warning">{error}</p>
                ))}
            </Section>
        </aside>
    );
}

interface IInvoiceDataViewer {
    invoice: ISyncInvoice;
    className?: string;
}

export function InvoiceDataViewer({
    invoice,
    className,
}: IInvoiceDataViewer) {
    const [activeTab, setActiveTab] = useState<DataTab>("view");
    const [copied, setCopied] = useState(false);

    const jsonContent = useMemo(() => {
        if (invoice.invoice == null) return "";

        try {
            const value = JSON.parse(invoice.invoice);

            return JSON.stringify(value, null, 2);
        } catch {
            return invoice.invoice;
        }
    }, [invoice.invoice]);

    const xmlContent = useMemo(() => {
        if (!invoice.xml_data) return "";

        return formatXml(invoice.xml_data);
    }, [invoice.xml_data]);

    // Ưu tiên XML; không có (hoặc không đọc được) thì dùng dữ liệu JSON của hóa đơn.
    const { invoicePdf, fromJson } = useMemo(() => {
        const fromXml = invoice.xml_data ? parseInvoiceXml(invoice.xml_data) : null;
        return fromXml
            ? { invoicePdf: fromXml, fromJson: false }
            : { invoicePdf: parseInvoiceJson(invoice.invoice), fromJson: true };
    }, [invoice.xml_data, invoice.invoice]);
    const content = activeTab === "json"
        ? jsonContent
        : xmlContent;

    const handleCopy = async () => {
        try {
            const invoicePdfPreview = {
                ...invoicePdf,
                items: invoicePdf?.items?.slice(0, 1) ?? [],
            };
            await navigator.clipboard.writeText(activeTab !== "view" ? content : JSON.stringify(invoicePdfPreview));
            setCopied(true);
            window.setTimeout(() => setCopied(false), 1500);
        } catch (error) {
            console.error("Copy failed:", error);
        }
    };

    const hasContent = Boolean(content.trim());
    const canCopy = activeTab === "view" ? invoicePdf !== null : hasContent;

    // const invoicePdf = useMemo(() => {
    //     const data = invoice?.xml_data ? parseInvoiceXml(invoice.xml_data) : null;

    //     if (!data) return null;

    //     return {
    //         ...data,
    //         items: Array.from({ length: 60 }, () => data.items).flat(),
    //     };
    // }, [invoice.xml_data]);

    const [url, setUrl] = useState({ url: "", path: "" });
    const handleGenerate = useCallback(async () => {
        if (!invoicePdf) return;
        const report: any = await syncInvoiceService.getReportTemplate();

        if (
            report.backgroundImage &&
            report.backgroundImage.startsWith("http")
        ) {
            report.backgroundImage = await imageUrlToBase64(
                report.backgroundImage
            );
        }

        for (const element of report.elements) {
            if (
                element.type === "image" &&
                typeof element.content === "string" &&
                element.content.startsWith("http")
            ) {
                setProgress(prev => ({ ...prev, message: "Đang xử lý hình ảnh" }));

                // Hóa đơn không có giá trị này (vd. mã QR) thì để trống, khỏi tải ảnh lỗi.
                const missing = element.content.includes("{value}") && !getFieldValue(invoicePdf, element.fieldName);
                const url = resolveImageUrl(
                    element.content,
                    invoicePdf,
                    element.fieldName
                );
                element.fieldName = "";
                element.content = missing ? "" : await imageUrlToBase64(url);
            }
        }
        const configDecimal = getInvoiceItemDecimals(invoicePdf.general.currency ?? "VND", invoicePdf.items);

        const path = await generatePdf([report], [{ ...invoicePdf, config: configDecimal }]) as string;
        const url = convertFileSrc(path);

        setUrl({ url, path });
    }, [invoicePdf]);

    const [progress, setProgress] = useState<IPdfProgress>({
        message: "Đang thực hiện...",
        currentReport: 1,
        totalReport: 1,
        current: 0,
        total: 0
    });

    const [failed, setFailed] = useState("");
    const generate = async () => {
        setFailed("");
        try {
            await handleGenerate();
        } catch (error) {
            console.error("Generate PDF failed:", error);
            setFailed(String(error));
        }
    };

    useEffect(() => {
        let unlisten: (() => void) | undefined;
        let disposed = false;

        const setup = async () => {
            const fn = await listen("pdf-progress", (event: any) => {
                setProgress(prev => ({ ...prev, ...event.payload }));
            });
            // Component đã unmount trước khi listen xong thì hủy ngay
            if (disposed) {
                fn();
                return;
            }
            unlisten = fn;
            await generate();
        };

        setup();

        return () => {
            disposed = true;
            unlisten?.();
        };
    }, []);

    return (
        <div className={clsx("flex h-screen min-h-0 shrink overflow-hidden rounded-lg border border-border bg-white", className)}>
            <InvoiceSummary invoice={invoice} detail={invoicePdf} />

            <div className="flex min-w-0 flex-1 flex-col">
                <div className="flex shrink-0 items-center justify-between gap-2 border-b border-border px-2 py-1.5">
                    <div className="flex gap-0.5 rounded-md bg-muted p-0.5" role="tablist">
                        {TABS.map(({ id, label, icon: Icon }) => (
                            <button
                                key={id}
                                type="button"
                                role="tab"
                                aria-selected={activeTab === id}
                                onClick={() => {
                                    setActiveTab(id);
                                    setCopied(false);
                                }}
                                className={clsx(
                                    "flex h-6 cursor-pointer items-center gap-1.5 rounded px-2.5 font-medium transition-colors",
                                    "focus:outline-none focus-visible:ring-1 focus-visible:ring-gray-400",
                                    activeTab === id ? "bg-white text-primary shadow-sm" : "text-muted-foreground hover:text-foreground",
                                )}
                            >
                                <Icon size={14} />
                                {label}
                            </button>
                        ))}
                    </div>
                    <Button
                        variant="ghost"
                        className="border-border"
                        disabled={!canCopy}
                        icon={copied ? <Check size={14} className="text-success" /> : <Copy size={14} />}
                        onClick={handleCopy}
                    >
                        {copied ? "Đã sao chép" : "Sao chép dữ liệu"}
                    </Button>
                </div>

                <div className="min-h-0 flex-1 overflow-auto bg-background">
                    {/* Chỉ ẩn khi đổi tab để không phải tải lại file PDF */}
                    <div className={clsx("h-full", activeTab !== "view" && "hidden")}>
                        {!invoicePdf ? (
                            <Notice icon={TriangleAlert} title="Không đọc được dữ liệu hóa đơn" text="Bạn vẫn xem được nội dung gốc ở mục XML và JSON." />
                        ) : failed ? (
                            <Notice
                                icon={TriangleAlert}
                                title="Không tạo được bản xem hóa đơn"
                                text={failed}
                                action={<Button variant="ghost" onClick={generate}>Thử lại</Button>}
                            />
                        ) : (
                            <div className="flex h-full flex-col">
                                {fromJson && (
                                    <p className="shrink-0 border-b border-border bg-warning-soft px-3 py-1.5 text-xs text-warning">
                                        {invoice.xml_data ? "Không đọc được XML" : "Hóa đơn chưa có XML"}, bản xem được tạo từ dữ liệu JSON
                                        {invoicePdf.items.length === 0 && " và chưa có chi tiết hàng hóa"}.
                                    </p>
                                )}
                                <div className="min-h-0 flex-1">
                                    <InvoicePreview urlPdf={url.url} progress={progress} />
                                </div>
                            </div>
                        )}
                    </div>

                    {activeTab !== "view" && (hasContent ? (
                        <SyntaxHighlighter
                            language={activeTab}
                            style={oneLight}
                            showLineNumbers
                            wrapLongLines={false}
                            customStyle={{
                                margin: 0,
                                padding: "12px 0",
                                background: "#ffffff",
                                fontSize: "12px",
                                lineHeight: "1.7",
                                minHeight: "100%",
                            }}
                            lineNumberStyle={{
                                minWidth: "48px",
                                paddingRight: "16px",
                                color: "#a1a1aa",
                                textAlign: "right",
                                userSelect: "none",
                            }}
                            codeTagProps={{
                                style: {
                                    fontFamily: "'JetBrains Mono', 'Fira Code', ui-monospace, Menlo, Consolas, monospace",
                                },
                            }}
                        >
                            {content}
                        </SyntaxHighlighter>
                    ) : (
                        <Notice icon={activeTab === "json" ? Braces : CodeXml} title={`Không có dữ liệu ${activeTab.toUpperCase()}`} />
                    ))}
                </div>
            </div>
        </div>
    );
}

const formatXml = (xml: string): string => {
    try {
        const parser = new DOMParser();
        const doc = parser.parseFromString(xml, "application/xml");

        const parserError = doc.querySelector("parsererror");

        if (parserError) {
            return xml;
        }

        const formatNode = (node: Node, level = 0): string => {
            const indent = "  ".repeat(level);
            const childIndent = "  ".repeat(level + 1);

            // Text node
            if (node.nodeType === Node.TEXT_NODE) {
                return node.textContent?.trim() || "";
            }

            // Comment
            if (node.nodeType === Node.COMMENT_NODE) {
                return `${indent}<!--${node.textContent}-->`;
            }

            if (node.nodeType !== Node.ELEMENT_NODE) {
                return "";
            }

            const element = node as Element;

            // Attributes
            const attributes = Array.from(element.attributes)
                .map(
                    (attr) =>
                        ` ${attr.name}="${attr.value}"`
                )
                .join("");

            const children = Array.from(element.childNodes)
                .filter((child) => {
                    if (child.nodeType === Node.TEXT_NODE) {
                        return child.textContent?.trim();
                    }

                    return true;
                });

            // Empty element
            if (children.length === 0) {
                return `${indent}<${element.tagName}${attributes}/>`;
            }

            // Chỉ có text
            const hasElementChild = children.some(
                (child) => child.nodeType === Node.ELEMENT_NODE
            );

            if (!hasElementChild) {
                const text = children
                    .map((child) => child.textContent ?? "")
                    .join("")
                    .trim();

                return `${indent}<${element.tagName}${attributes}>${text}</${element.tagName}>`;
            }

            // Có child element
            const childContent = children
                .map((child) => formatNode(child, level + 1))
                .filter(Boolean)
                .join("\n");

            return [
                `${indent}<${element.tagName}${attributes}>`,
                childContent,
                `${indent}</${element.tagName}>`,
            ].join("\n");
        };

        return formatNode(doc.documentElement);
    } catch {
        return xml;
    }
};

const getFieldValue = (data: Record<string, any>, fieldName?: string) => {
    if (!fieldName) return "";

    const value = data[fieldName];

    if (value == null) return "";

    return typeof value === "string"
        ? value
        : String(value);
};

const resolveImageUrl = (
    url: string,
    invoice: Record<string, any>,
    fieldName?: string
) => {
    if (!url.includes("{value}")) return url;

    const value = getFieldValue(invoice, fieldName);

    return url.replace("{value}", encodeURIComponent(value));
};