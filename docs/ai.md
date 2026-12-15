# 模型网关：四种协议怎么统一

`wink-ai` 是 BYOK 网关：用户填自己的 API Key，请求直接发往用户配置的地址。
没有中转、不代理、不额外保存任何东西。

## 一层契约

`wink-core::chat` 定义了与供应商无关的报文，是 `wink-ai` 与 `wink-agent` 之间的契约：

```rust
ChatRequest  { model_name: String, chat_messages: Vec<ChatMessage>,
                system_prompt: Option<String>, tool_specs: Vec<ToolSpec>,
                sampling_temperature: Option<f32>, max_output_tokens: Option<u32>,
                reasoning_effort: Option<ReasoningEffort> }
ChatMessage  { message_role: ChatRole, message_content: String,
                reasoning_content: Option<String>, tool_calls: Vec<ToolCall>,
                tool_call_id: Option<String>, tool_name: Option<String> }
ToolSpec     { tool_name, tool_description, tool_parameters }
ToolCall     { tool_call_id: String, tool_name: String, tool_arguments: String }
StreamEvent  = Text(String) | Reasoning(String) | ToolCall(ToolCall) | Usage(Usage)
ChatResult   { reply_message: ChatMessage, token_usage: Option<Usage> }
Usage        { input_tokens, output_tokens, cache_read_tokens,
                cache_write_tokens, reasoning_tokens }
```

几个约定：

- **工具参数是字符串。** 各家协议不一致，适配器负责转成 JSON 对象再转回字符串。
- **工具调用整条送出。** 流里的参数是分片来的，适配器拼齐后才发一个完整 `ToolCall`，
  上层拿到的调用可以直接执行。
- **可选字段不出现。** 序列化时空的 `reasoning_content`、`tool_calls` 直接省略，
  请求体保持干净。
- **工具定义是严格 object schema。** `ToolSpec::object` 统一生成
  `additionalProperties: false`，所有工具都拒绝多余参数。
- **推理 token 不计入总量。** `Usage::total()` 只加输入、输出与两个缓存字段，
  因为推理 token 是输出的子集，加进去会重复计数。
- **`ChatModel` 是智能体唯一认识的模型入口。** `Gateway` 把 `Client` 包成
  `ChatModel`；测试用按剧本回复的假模型实现同一个 trait。

## 四个适配器

每个协议一个模块，对外是同一组函数名，签名基本一致：

```rust
fn chat_url(base_url: &str) -> String
fn models_url(base_url: &str) -> String
fn headers(builder, api_key) -> HeaderBuilder
fn body(request: &ChatRequest, stream: bool) -> Value
fn on_event(state: &mut Stream, data: &Value, sink: &mut dyn FnMut(StreamEvent)) -> Result<()>
fn finish(state: &mut Stream, sink: &mut dyn FnMut(StreamEvent))
fn parse_response(value: &Value) -> Result<ChatResult>
fn parse_models(value: &Value) -> Vec<String>
```

两处例外：

- **Anthropic 的 `on_event` 多一个 SSE 事件名参数**：
  `on_event(state, sse_event_name, data, sink)`。Anthropic 用 `event:` 区分事件类型，
  光看 `data:` 分不出正文、思考还是工具调用。
- **Gemini 的 `chat_url` 多一个模型名参数**（模型名在路径里），`body` 少一个 `stream`
  参数（流式与否体现在端点上：流式用 `streamGenerateContent?alt=sse`，非流式用
  `generateContent`，所以 Gemini 另有 `sync_url(base_url, model)`）。

因此 `client.rs` 只需要按 `endpoint.protocol` 分派。**加一个新协议 = 加一个模块 +
加一个 match 分支。**

### 各家协议的实际差别

| | OpenAI Chat Completions | Anthropic Messages | Gemini | OpenAI Responses |
| --- | --- | --- | --- | --- |
| 端点 | `/chat/completions` | `/v1/messages` | `/models/{model}/streamGenerateContent?alt=sse` | `/responses` |
| 系统提示 | `messages[0].role=system` | 顶层 `system` | `systemInstruction` | 顶层 `instructions` |
| 消息容器 | `messages` | `messages`（内容块数组） | `contents`（角色只有 user / model） | `input` 数组 |
| 工具定义 | `tools[].function` | `tools[].input_schema` | `tools[].functionDeclarations` | `tools[].type=function` |
| 工具参数 | 字符串 | JSON 对象 | 对象 | 字符串 |
| 工具结果 | `role: tool` + `tool_call_id` | 用户消息里的 `tool_result` 块 | `parts[].functionResponse` | `function_call_output` 项 |
| 思考内容 | `delta.reasoning_content` 或 `delta.reasoning` | `thinking` 块 | `parts[].thought` | `reasoning` 项的 `summary` |
| 用量 | `prompt_tokens` / `completion_tokens` | `input_tokens` / `output_tokens`，**分两段** | `usageMetadata` | `input_tokens` / `output_tokens` |
| 鉴权头 | `Authorization: Bearer` | `x-api-key` + `anthropic-version` | `x-goog-api-key` | `Authorization: Bearer` |

容易踩的地方：

- **Anthropic 的用量分两段**：`message_start` 带输入 token，`message_delta` 带输出 token，
  需要合并成一条。
- **Gemini 的工具结果必须是对象**：内容能解析成 JSON 对象就原样传，否则包在 `result` 字段里。
- **Gemini 不接受 `additionalProperties`**：schema 要收窄，`type` 转小写。
- **OpenAI 的思考内容字段名各家不同**：`reasoning_content` 与 `reasoning` 都读。
- **Responses 的工具调用要等 `output_item.done`**：流里先来 `output_item.added`
  说明类型，`done` 时才带完整参数；消息类型的项结束时不会变成工具调用。
- **Anthropic 的空助手消息也要有一个内容块**，否则请求会被供应商拒绝。

## SSE 读取

`sse.rs` 与供应商无关，读取统一的流格式：

- 事件按空行切开；流末尾没有空行时最后一个事件也会交出来。
- `event:` 是事件名（Anthropic 用它区分事件类型），`data:` 是内容。
- 其他字段（`: keep-alive`、`id:`、`retry:`）忽略；冒号后可以有一个空格，也可以没有。
- 多行 `data:` 用换行连接；只有事件名没有数据不算事件，事件名不跨事件沿用。
- `data: [DONE]` 与空文本不算数据。
- 每读一行都检查取消标志，置位就返回 `Error::Cancelled`，所以「停止生成」即时生效。

`LineReader` 按行切分并去掉 `\r\n`，非 UTF-8 行报 `Error::Parse`。

## 客户端

`Client` 是统一入口：

```rust
Client::chat(endpoint, request, cancel, sink) -> ChatResult   // 流式
Client::complete(endpoint, request) -> ChatResult             // 非流式
Client::models(endpoint) -> Vec<String>                        // 模型列表
```

`chat` 流程：

```
校验配置（地址非空、http(s) 前缀、密钥非空）
  → 按协议选 (url, body)
  → 发请求
  → sse::events(reader, cancel, |event| adapter::on_event(state, ...))
  → adapter::finish(state, ...)
  → 取消了就报 Cancelled，否则返回拼好的完整回复
```

`Collector` 是「边转发边累积」的适配层：把统一事件流同时喂给调用方回调，并累积成
`ChatResult`（正文、思考内容、工具调用、用量）。上层既能实时显示，又能拿到最终结果。

`Client` 的默认配置：

- 连接与响应头超时 30 秒；读取响应正文的间隔超时 300 秒（不是整段生成的总时长）。
- 流式响应正文上限 512 MB；模型列表响应上限 16 MB；错误正文截短到 2000 字符。
- HTTP 错误状态由客户端自己读出正文，返回 `Error::Status { status, body }`，
  不交给底层库吞掉错误信息。
- `ureq` 使用纯 Rust 实现，不依赖系统 OpenSSL；User-Agent 为 `wink/<版本>`。

## 地址怎么拼

用户填 Base URL 的习惯不一样，有的填根地址，有的填完整端点。两边都支持：

- `has_endpoint(base)`：判断是否已经写了 `/chat/completions`、`/messages`、
  `/responses` 或 `/models` 这类具体端点。
- `strip_endpoint(base)`：把端点剥掉，得到根地址。
- `join_url(base, path)`：拼 URL，不产生双斜杠。

Anthropic 的规则稍不同：Base URL 里没有 `/v1` 时自动补 `/v1`，已有 `/v1` 时只补
`/messages`。Gemini 允许 Base URL 以 `/models` 结尾，构造端点前会先剥掉。

## 错误

```rust
Error::Http(String)              // 网络层
Error::Status { status, body }   // 供应商返回的错误状态（正文截短）
Error::Parse(String)             // 响应无法解析
Error::Stream(String)            // 流式响应中途报告的错误
Error::Cancelled                 // 请求被取消
Error::Config(String)            // 配置有误（地址为空、缺少密钥等）
```

配置错误在**发请求之前**就检查，填错地址不会白等一次超时。

流里的错误（供应商在 SSE 数据里报告的失败）与 HTTP 错误分开：前者是 `Stream`，
后者是 `Status`。这样界面能区分「密钥不对」和「生成到一半被限流」。
`wink_ai::Error` 与 `wink_core::Error` 通过 `From` 互转，取消保持为取消，其余归为
`Provider` 错误。

## 优势与取舍

- 优势：四种协议共用一套上层报文与事件流，智能体不需要知道供应商细节；SSE 解析与
  取消独立于协议，行为一致；流式增量实时可见，最终结果一次返回。
- 取舍：协议差异全部由适配器手工翻译，新增供应商需要补齐请求、流事件、整段响应与
  模型列表四组函数；没有实现非流式工具调用的复杂分页或重试策略，失败由界面提示用户
  重试；SSE 解析只覆盖文本事件与 `[DONE]`，不处理二进制或自定义帧。
