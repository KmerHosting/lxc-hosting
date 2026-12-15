/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly NEXT_PUBLIC_DASH_URL?: string;
}

declare module "@carbon/icons/es/*" {
  const icon: import("./components/ui/icon").IconDescriptor;
  export default icon;
}
