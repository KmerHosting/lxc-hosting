import { SiteHeader, SiteFooter } from "@/components/site/SiteChrome";
import { CarbonPage, PageHero, PageSection, Prose } from "@/components/site/Page";
import { publicSeo } from "@/lib/seo";
import { setHead } from "@/lib/head";
export default function About() {
  setHead(publicSeo({
      title: "About — YourTinyServer",
      description:
        "YourTinyServer is a KmerHosting LLC brand offering tiny, fast, root-access LXC Linux servers.",
      path: "/about",
    }));
  return (
    <>
      <SiteHeader />
      <CarbonPage>
        <PageHero
          title={<>About YourTinyServer</>}
          lead={
            "Tiny Linux servers. Full root access. Built for developers who want a real server, not a shared hosting sandbox."
          }
        />
        <PageSection narrow>
          <Prose>
            <p>
              YourTinyServer is a product of <strong>KmerHosting LLC</strong>, an independent
              hosting company operating cloud infrastructure since 2019. We built YourTinyServer
              around a single idea: give developers the smallest, fastest, cheapest root Linux
              server that can still run a real workload.
            </p>

            <h2>What we do</h2>
            <p>
              We rent LXC-based Linux containers with dedicated CPU shares, guaranteed RAM, NVMe
              storage, shared IPv4 and IPv6 connectivity. That's it. No shared cPanel. No overbooked
              "unlimited" plans.
            </p>

            <h2>What we don't do</h2>
            <p>
              YourTinyServer does not sell <strong>domain names</strong>,
              <strong> SSL certificates</strong>, <strong>professional email addresses</strong>,
              website builders, or managed WordPress. If you need any of those, buy them from{" "}
              <a href="https://kmerhosting.com" target="_blank" rel="noopener noreferrer">
                KmerHosting
              </a>{" "}
              or any registrar you prefer, and point them at your server.
            </p>

            <h2>Parent company</h2>
            <p>
              YourTinyServer is operated by KmerHosting LLC. Corporate information, shared legal
              terms and support policies are aligned with those published on{" "}
              <a href="https://kmerhosting.com" target="_blank" rel="noopener noreferrer">
                kmerhosting.com
              </a>
              .
            </p>
          </Prose>
        </PageSection>
      </CarbonPage>
      <SiteFooter />
    </>
  );
}
