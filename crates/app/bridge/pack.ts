const toBytes = (value: unknown): Uint8Array | null => {
  if (value instanceof ArrayBuffer) {
    return new Uint8Array(value);
  }
  if (ArrayBuffer.isView(value)) {
    return new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
  }
  return null;
};

/**
 * A call as one message: a header's length, the header (JSON), then the bytes of its binary
 * arguments, each of which is `{ "$bytes": length }` in the header. JSON alone would turn every
 * byte into text.
 */
export function pack(channel: string, args: unknown[]): Uint8Array {
  const blobs: Uint8Array[] = [];
  const header = new TextEncoder().encode(
    JSON.stringify({
      channel,
      args: args.map((value) => {
        const bytes = toBytes(value);
        if (!bytes) {
          return value === undefined ? null : value;
        }
        blobs.push(bytes);
        return { $bytes: bytes.byteLength };
      }),
    }),
  );
  const size = blobs.reduce((sum, blob) => sum + blob.byteLength, 4 + header.byteLength);
  const message = new Uint8Array(size);
  new DataView(message.buffer).setUint32(0, header.byteLength, true);
  message.set(header, 4);
  let at = 4 + header.byteLength;
  for (const blob of blobs) {
    message.set(blob, at);
    at += blob.byteLength;
  }
  return message;
}
