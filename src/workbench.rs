use gpui_kit::prelude::FluentBuilder;

use crate::engine::{Engine, Event, Operation, Outcome, Request};
use gpui_kit::{
    component::{
        button::*,
        input::{Editor, EditorState, Input, InputState},
        *,
    },
    *,
};
use std::time::{Duration, Instant};

const INK: u32 = 0x20352f;
const MUTED: u32 = 0x79867f;
const LINE: u32 = 0xe0e7e2;
const ACCENT: u32 = 0x248366;
const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
use crate::{CancelRequest, SendRequest};

pub(crate) struct Workbench {
    method: usize,
    url: Entity<InputState>,
    timeout: Entity<InputState>,
    request_headers: Entity<EditorState>,
    request_body: Entity<EditorState>,
    response: Entity<EditorState>,
    request_tab: usize,
    response_tab: usize,
    response_wrap: bool,
    text: String,
    headers: String,
    status: Option<u16>,
    state: String,
    error: Option<String>,
    bytes: usize,
    started: Option<Instant>,
    elapsed: Duration,
    generation: u64,
    operation: Option<Operation>,
    poll: Option<Task<()>>,
    engine: Engine,
    sample_base: String,
}

impl Workbench {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sample_base =
            std::env::var("REQMAN_SAMPLE_BASE").unwrap_or_else(|_| "https://httpbin.org".into());
        Self {
            method: 0,
            url: cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(format!("{sample_base}/get"))
                    .placeholder("https://api.example.com")
            }),
            timeout: cx.new(|cx| InputState::new(window, cx).default_value("30")),
            request_headers: cx.new(|cx| {
                EditorState::new(window, cx)
                    .soft_wrap(false)
                    .line_number(true)
                    .default_value("Accept: application/json")
                    .placeholder("Header-Name: value")
            }),
            request_body: cx.new(|cx| {
                EditorState::new(window, cx)
                    .soft_wrap(false)
                    .line_number(true)
                    .default_value("{\n  \"message\": \"你好，Reqman\"\n}")
            }),
            response: cx.new(|cx| {
                EditorState::new(window, cx)
                    .soft_wrap(false)
                    .line_number(true)
                    .placeholder("发送请求，开始检查响应。")
            }),
            request_tab: 0,
            response_tab: 0,
            response_wrap: false,
            text: String::new(),
            headers: String::new(),
            status: None,
            state: "就绪".into(),
            error: None,
            bytes: 0,
            started: None,
            elapsed: Duration::ZERO,
            generation: 0,
            operation: None,
            poll: None,
            engine: Engine::new(),
            sample_base,
        }
    }

    fn sample(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.operation.is_some() {
            return;
        }
        let (path, method, headers) = match index {
            1 => (
                "/post",
                1,
                "Content-Type: application/json\nAccept: application/json",
            ),
            2 => ("/stream/20", 0, "Accept: application/json"),
            3 => ("/status/400", 0, "Accept: application/json"),
            _ => ("/get", 0, "Accept: application/json"),
        };
        self.method = method;
        self.url.update(cx, |state, cx| {
            state.set_value(format!("{}{path}", self.sample_base), window, cx)
        });
        self.request_headers
            .update(cx, |state, cx| state.set_value(headers, window, cx));
        self.request_tab = usize::from(method == 1);
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.operation.is_some() {
            return;
        }
        let seconds = self
            .timeout
            .read(cx)
            .value()
            .trim()
            .parse::<u64>()
            .unwrap_or(0);
        let body = if matches!(METHODS[self.method], "GET" | "HEAD") {
            String::new()
        } else {
            self.request_body.read(cx).value().to_string()
        };
        let request = match Request::parse(
            METHODS[self.method],
            &self.url.read(cx).value(),
            &self.request_headers.read(cx).value(),
            body,
            seconds,
        ) {
            Ok(request) => request,
            Err(error) => {
                self.error = Some(error);
                cx.notify();
                return;
            }
        };
        self.generation += 1;
        let generation = self.generation;
        self.text.clear();
        self.headers.clear();
        self.status = None;
        self.bytes = 0;
        self.error = None;
        self.elapsed = Duration::ZERO;
        self.started = Some(Instant::now());
        self.state = "正在连接…".into();
        self.sync_response(window, cx);
        let (operation, events) = self.engine.start(request);
        self.operation = Some(operation);
        self.poll = Some(cx.spawn_in(window, async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                let batch: Vec<_> = events.try_iter().collect();
                let finished = batch.iter().any(|event| matches!(event, Event::End(_)));
                let alive = view.update_in(cx, |this, window, cx| {
                    if this.generation != generation {
                        return false;
                    }
                    let dirty = !batch.is_empty();
                    for event in batch {
                        match event {
                            Event::Headers {
                                status,
                                headers,
                                url: _url,
                            } => {
                                this.status = Some(status);
                                this.headers = headers;
                                this.state = "正在接收…".into();
                            }
                            Event::Text { text, bytes } => {
                                this.text.push_str(&text);
                                this.bytes = bytes;
                            }
                            Event::End(outcome) => {
                                this.state = match outcome {
                                    Outcome::Completed => "已完成".into(),
                                    Outcome::Cancelled => "已取消 · 已保留接收内容".into(),
                                    Outcome::TimedOut => "请求超时 · 已保留接收内容".into(),
                                    Outcome::Failed(error) => {
                                        this.error = Some(error);
                                        "请求失败".into()
                                    }
                                };
                                this.operation = None;
                            }
                        }
                    }
                    this.elapsed = this.started.map(|t| t.elapsed()).unwrap_or_default();
                    if dirty {
                        this.sync_response(window, cx);
                    }
                    cx.notify();
                    true
                });
                if finished || !matches!(alive, Ok(true)) {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(operation) = &mut self.operation {
            operation.cancel();
            self.state = "正在取消…".into();
            cx.notify();
        }
    }

    fn sync_response(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = if self.response_tab == 1 {
            self.headers.clone()
        } else {
            self.text.clone()
        };
        self.response
            .update(cx, |state, cx| state.set_value(text, window, cx));
    }

    fn format_json(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match serde_json::from_str::<serde_json::Value>(&self.text) {
            Ok(value) => {
                let pretty = serde_json::to_string_pretty(&value).unwrap();
                self.response_tab = 0;
                self.response
                    .update(cx, |state, cx| state.set_value(pretty, window, cx));
                self.error = None;
            }
            Err(_) => self.error = Some("正文不是完整的 JSON；原始文本已保留".into()),
        }
        cx.notify();
    }
}

impl Render for Workbench {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.operation.is_some();
        let status = self
            .status
            .map(|s| format!("{s}"))
            .unwrap_or_else(|| "—".into());
        let status_color = if self.status.is_some_and(|s| s >= 400) {
            0xb65636
        } else {
            ACCENT
        };
        div()
            .id("reqman-workbench")
            .key_context("Reqman")
            .h_flex()
            .size_full()
            .bg(rgb(0xfafbfa))
            .text_color(rgb(INK))
            .on_action(cx.listener(|this, _: &SendRequest, window, cx| this.send(window, cx)))
            .on_action(cx.listener(|this, _: &CancelRequest, _, cx| this.cancel(cx)))
            .child(
                div()
                    .v_flex()
                    .w(px(210.))
                    .h_full()
                    .flex_shrink_0()
                    .bg(rgb(0xf0f4f0))
                    .border_r_1()
                    .border_color(rgb(LINE))
                    .p_5()
                    .gap_6()
                    .child(
                        div()
                            .h_flex()
                            .gap_3()
                            .pt_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(34.))
                                    .rounded_lg()
                                    .bg(rgb(INK))
                                    .text_color(rgb(0xffffff))
                                    .font_weight(FontWeight::BOLD)
                                    .child("R"),
                            )
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Reqman"),
                            ),
                    )
                    .child(
                        div()
                            .v_flex()
                            .gap_1()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child("Rust-native.")
                            .child("No WebView."),
                    )
                    .child(
                        div()
                            .v_flex()
                            .gap_3()
                            .mt_5()
                            .child(div().text_xs().text_color(rgb(MUTED)).child("快速开始"))
                            .children(
                                [
                                    ("GET", "读取 JSON"),
                                    ("POST", "发送 JSON"),
                                    ("GET", "流式文本"),
                                    ("GET", "错误响应"),
                                ]
                                .into_iter()
                                .enumerate()
                                .map(|(i, (method, title))| {
                                    div()
                                        .id(("sample", i))
                                        .h_flex()
                                        .gap_2()
                                        .px_2()
                                        .py_3()
                                        .rounded_md()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgb(0xe3ebe4)))
                                        .child(
                                            div()
                                                .w(px(36.))
                                                .text_xs()
                                                .text_color(rgb(ACCENT))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(method),
                                        )
                                        .child(div().text_sm().child(title))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.sample(i, window, cx)
                                        }))
                                }),
                            ),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .v_flex()
                            .gap_2()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(concat!("开发预览版  /  ", env!("CARGO_PKG_VERSION")))
                            .child("请求草稿暂存于内存")
                            .child("退出后清空"),
                    ),
            )
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        div()
                            .h_flex()
                            .h(px(64.))
                            .flex_shrink_0()
                            .px_6()
                            .justify_between()
                            .border_b_1()
                            .border_color(rgb(LINE))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("请求工作台"),
                            )
                            .child(div().text_xs().text_color(rgb(MUTED)).child(
                                if cfg!(target_os = "macos") {
                                    "⌘ Enter 发送请求"
                                } else {
                                    "Ctrl Enter 发送请求"
                                },
                            )),
                    )
                    .child(
                        div()
                            .v_flex()
                            .p_5()
                            .gap_3()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .h_flex()
                                    .gap_1()
                                    .children(METHODS.iter().enumerate().map(|(i, method)| {
                                        Button::new(("method", i))
                                            .small()
                                            .ghost()
                                            .label(*method)
                                            .selected(self.method == i)
                                            .disabled(busy)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.method = i;
                                                cx.notify();
                                            }))
                                    })),
                            )
                            .child(
                                div()
                                    .h_flex()
                                    .gap_3()
                                    .child(
                                        Input::new(&self.url)
                                            .disabled(busy)
                                            .aria_label("请求 URL")
                                            .flex_1(),
                                    )
                                    .child(
                                        Button::new("send-request")
                                            .primary()
                                            .label("发送请求 ↗")
                                            .disabled(busy)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.send(window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("cancel-request")
                                            .label("取消")
                                            .disabled(!busy)
                                            .on_click(
                                                cx.listener(|this, _, _, cx| this.cancel(cx)),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .h_flex()
                                    .gap_2()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child("超时")
                                    .child(
                                        Input::new(&self.timeout)
                                            .w(px(60.))
                                            .small()
                                            .disabled(busy)
                                            .aria_label("超时秒数"),
                                    )
                                    .child("秒")
                                    .child(div().flex_1())
                                    .child("UTF-8 文本 · 接收上限 4 MiB · 不自动跳转"),
                            ),
                    )
                    .when_some(self.error.clone(), |this, error| {
                        this.child(
                            div()
                                .mx_5()
                                .mb_3()
                                .px_3()
                                .py_2()
                                .rounded_md()
                                .bg(rgb(0xffeee4))
                                .text_color(rgb(0xa14e30))
                                .text_sm()
                                .child(error),
                        )
                    })
                    .child(
                        div()
                            .h_flex()
                            .flex_1()
                            .min_h_0()
                            .px_5()
                            .pb_5()
                            .gap_4()
                            .child(
                                div()
                                    .v_flex()
                                    .w(relative(0.40))
                                    .min_w_0()
                                    .h_full()
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(rgb(LINE))
                                    .bg(rgb(0xffffff))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_flex()
                                            .px_3()
                                            .h(px(48.))
                                            .flex_shrink_0()
                                            .gap_1()
                                            .border_b_1()
                                            .border_color(rgb(LINE))
                                            .children(
                                                ["请求头", "请求体"].into_iter().enumerate().map(
                                                    |(i, title)| {
                                                        Button::new(("request-tab", i))
                                                            .small()
                                                            .ghost()
                                                            .selected(self.request_tab == i)
                                                            .label(title)
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.request_tab = i;
                                                                    cx.notify();
                                                                },
                                                            ))
                                                    },
                                                ),
                                            ),
                                    )
                                    .child(
                                        div().flex_1().min_h_0().p_2().child(
                                            Editor::new(if self.request_tab == 0 {
                                                &self.request_headers
                                            } else {
                                                &self.request_body
                                            })
                                            .h_full()
                                            .bordered(false)
                                            .disabled(busy)
                                            .aria_label(if self.request_tab == 0 {
                                                "请求头编辑器"
                                            } else {
                                                "请求体编辑器"
                                            }),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .px_4()
                                            .py_3()
                                            .text_xs()
                                            .text_color(rgb(MUTED))
                                            .border_t_1()
                                            .border_color(rgb(LINE))
                                            .child(if self.request_tab == 0 {
                                                "每行一条请求头 · 支持同名字段"
                                            } else {
                                                "文本请求体 · GET / HEAD 不发送正文"
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(rgb(LINE))
                                    .bg(rgb(0xffffff))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_flex()
                                            .h(px(48.))
                                            .px_3()
                                            .gap_2()
                                            .flex_shrink_0()
                                            .border_b_1()
                                            .border_color(rgb(LINE))
                                            .children(
                                                ["响应正文", "响应头"].into_iter().enumerate().map(
                                                    |(i, title)| {
                                                        Button::new(("response-tab", i))
                                                            .small()
                                                            .ghost()
                                                            .selected(self.response_tab == i)
                                                            .label(title)
                                                            .on_click(cx.listener(
                                                                move |this, _, window, cx| {
                                                                    this.response_tab = i;
                                                                    this.sync_response(window, cx);
                                                                    cx.notify();
                                                                },
                                                            ))
                                                    },
                                                ),
                                            )
                                            .child(div().flex_1())
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(status_color))
                                                    .child(status),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .h_flex()
                                            .px_3()
                                            .py_2()
                                            .gap_2()
                                            .flex_shrink_0()
                                            .child(
                                                Button::new("format-json")
                                                    .small()
                                                    .ghost()
                                                    .label("格式化 JSON")
                                                    .disabled(busy || self.text.is_empty())
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.format_json(window, cx)
                                                        },
                                                    )),
                                            )
                                            .child(
                                                Button::new("response-wrap")
                                                    .small()
                                                    .ghost()
                                                    .label("自动换行")
                                                    .selected(self.response_wrap)
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.response_wrap =
                                                                !this.response_wrap;
                                                            this.response.update(
                                                                cx,
                                                                |state, cx| {
                                                                    state.set_soft_wrap(
                                                                        this.response_wrap,
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            );
                                                            cx.notify();
                                                        },
                                                    )),
                                            )
                                            .child(
                                                Button::new("copy-response")
                                                    .small()
                                                    .ghost()
                                                    .label("复制")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        cx.write_to_clipboard(
                                                            ClipboardItem::new_string(
                                                                this.response
                                                                    .read(cx)
                                                                    .value()
                                                                    .to_string(),
                                                            ),
                                                        )
                                                    })),
                                            ),
                                    )
                                    .child(
                                        div().flex_1().min_h_0().px_2().child(
                                            Editor::new(&self.response)
                                                .h_full()
                                                .readonly(true)
                                                .bordered(false)
                                                .aria_label("响应内容"),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .h_flex()
                                            .px_4()
                                            .py_3()
                                            .gap_3()
                                            .text_xs()
                                            .text_color(rgb(MUTED))
                                            .border_t_1()
                                            .border_color(rgb(LINE))
                                            .child(self.state.clone())
                                            .child(div().flex_1())
                                            .child(format!("{} ms", self.elapsed.as_millis()))
                                            .child(format!("{} B", self.bytes)),
                                    ),
                            ),
                    ),
            )
    }
}
