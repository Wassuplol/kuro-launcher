import { PageFrame } from "../components/PageFrame";
import { VersionsBody } from "../panels/VersionsPanel";

export function VersionsScreen() {
  return (
    <PageFrame
      title="Versions"
      subtitle="The clients on this machine, and what Roblox is serving"
    >
      <VersionsBody />
    </PageFrame>
  );
}
