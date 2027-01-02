export interface Env {
  FORWARD_TO?: string;
}

export default {
  async email(message: ForwardableEmailMessage, env: Env): Promise<void> {
    const raw = await new Response(message.raw).arrayBuffer();
    console.log("Inbound email", {
      from: message.from,
      to: message.to,
      bytes: raw.byteLength,
    });
    if (env.FORWARD_TO) {
      await message.forward(env.FORWARD_TO);
    }
  },
};
