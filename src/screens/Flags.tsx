import { PageFrame } from "../components/PageFrame";
import { FlagsBody } from "../panels/FlagsPanel";

export function FlagsScreen() {
  return (
    <PageFrame
      title="Flags"
      subtitle="Named flag profiles, resolved per account, game and global"
    >
      <FlagsBody />
    </PageFrame>
  );
}
