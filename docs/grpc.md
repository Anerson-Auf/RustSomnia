# Call a gRPC method

Press `Ctrl+Shift+P` and choose `gRPC client`. Enter the server origin, including the scheme and port. Use `https` for TLS with system trust or `http` for a plaintext HTTP/2 development server such as `http://127.0.0.1:50051`. No workspace cookies, headers or authentication are attached.

Choose `Open .proto` and select the service and its imports together. Imports resolve by file name and include well-known Google types. The client reads only the selected files (up to 64 files and 4 MiB total). Alternatively, `Reflection` asks the server for its v1 service descriptions. Reload reflection after changing servers.

Pick a method and enter protobuf JSON. For example, call `grpc.health.v1.Health/Check` with `{}` to check the whole server.

## Interactive streams

Choose `Start stream`. A server stream sends the current request once and displays each response immediately. For a client or bidirectional stream, enter a single message and press `Send` or `Ctrl+Enter` for each message. An invalid message leaves the stream open. If the four-message queue fills, wait and retry.

Choose `Finish sending` to close the outgoing side and keep listening for replies. `Cancel` stops both directions. The message list follows the latest event. Click an event to inspect it and choose `Follow latest` to resume. Outgoing entries record queuing, not delivery.

Enter text metadata as a JSON object such as `{"x-team":"qa"}`. Use lowercase keys. Reserved transport headers and binary values are rejected. Only method calls use this metadata. Inspect response headers and trailers after a successful call. Common credential fields are hidden. Review custom values before sharing a response.

Set an optional deadline of 1 to 3600 seconds. A batch call also respects the application timeout. With a blank deadline live streams stay open until cancellation, completion or a connection error. Each input is limited to 1 MiB and each response to 4 MiB. The view retains the latest 128 events within a 4 MiB JSON budget. Older entries expire. Closing the dialog cancels the call and clears its state.

## Saved calls

Enter a name and choose `Save call` to store the address, schema, method, request JSON, deadline and metadata together in protected local storage. Saving the same name replaces that entry. Each workspace and environment has its own set of up to 64 calls within 16 MiB. Enter a name and choose `Open saved` to restore without contacting the server. With an empty name the button lists saved names. Responses and stream history are excluded.

The schema picker accepts selected .proto files or one compiled FileDescriptorSet (.binpb, .protoset or .fds), including local exports from Buf. A restored call uses its saved descriptor snapshot. Reload the schema to update it.

## Batch calls

`Invoke` uses the application request timeout. Use a JSON array for a finite client stream. Server streams return a JSON array at completion. The limits are 128 messages each way, 1 MiB total input and 4 MiB total output.

## Unary calls in Runner

Open a saved call or configure a unary method. Choose Open in Runner. This copies the current method, schema, address, input, metadata and deadline into a temporary step. It does not send anything until you confirm Run. Other HTTP requests start deselected. You can select them, reorder the list and repeat the run.

Use step checks for a JSON pointer, schema, numeric range or elapsed time. The earlier of the call deadline and Runner timeout takes effect. Status 0 means the gRPC call succeeded. A JSON check can still fail. HTTP status and media type checks apply to HTTP steps only.

Unary steps use the original message on every iteration. They do not support datasets, actions, output bindings or scenario export. Save the call in the gRPC client to reuse it. Streams stay in the interactive client.
