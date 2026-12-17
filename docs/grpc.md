# Call a gRPC method

Press `Ctrl+Shift+P` and choose `gRPC client`. Enter the server origin, including the scheme and port. Use `https` for TLS with system trust or `http` for a plaintext HTTP/2 development server such as `http://127.0.0.1:50051`. No workspace cookies, headers or authentication are attached.

Choose `Open .proto` and select the service and its imports together. Imports resolve by file name and include well-known Google types. The client reads only the selected files (up to 64 files and 4 MiB total). Alternatively, `Reflection` asks the server for its v1 service descriptions. Reload reflection after changing servers.

Pick a method, enter protobuf JSON and press `Ctrl+Enter`. For example, call `grpc.health.v1.Health/Check` with `{}` to check the whole server. For a client stream, enter a JSON array of messages. Server streams return a JSON array when the stream ends. Interactive streams are outside this workflow.

The limit is 128 messages each way, 1 MiB of input JSON and 4 MiB of output JSON. Cancel stops the local call. Closing the window discards the schema, request and result. The application request timeout applies.
