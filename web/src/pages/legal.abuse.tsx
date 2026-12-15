import { Tile } from "@/components/ui/carbon";
import { SiteHeader, SiteFooter } from "@/components/site/SiteChrome";
import { CarbonPage, PageHero, PageSection, Prose } from "@/components/site/Page";
import { publicSeo } from "@/lib/seo";
import { setHead } from "@/lib/head";
export default function Abuse() {
  setHead(publicSeo({
      title: "Abuse & Acceptable Use — YourTinyServer",
      description:
        "Report abuse and read the YourTinyServer Acceptable Use Policy, aligned with KmerHosting LLC.",
      path: "/legal/abuse",
    }));
  return (
    <>
      <SiteHeader />
      <CarbonPage>
        <PageHero title={<>Abuse &amp; Acceptable Use Policy</>} />
        <PageSection narrow>
          <Prose>
            <Tile class="kh-note">
              <p>
                YourTinyServer is operated by <strong>KmerHosting LLC</strong>. This AUP is aligned
                with, and incorporates by reference, the policy published at{" "}
                <a
                  href="https://kmerhosting.com/legal/abuse"
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  kmerhosting.com/legal/abuse
                </a>
                .
              </p>
            </Tile>

            <h2>Report abuse</h2>
            <p>
              Email <a href="mailto:abuse@kmerhosting.com">abuse@kmerhosting.com</a> with:
            </p>
            <ul>
              <li>The offending IP address or hostname</li>
              <li>Timestamps in UTC</li>
              <li>Log excerpts or headers where relevant</li>
            </ul>

            <h2>Prohibited use</h2>
            <ul>
              <li>Spam, phishing, malware distribution.</li>
              <li>DDoS, port scanning, unauthorized intrusion.</li>
              <li>Content that is illegal in the server's jurisdiction or in the United States.</li>
              <li>Child sexual abuse material — reported to authorities on sight.</li>
              <li>Cryptomining on shared CPU plans.</li>
            </ul>

            <h2>Enforcement</h2>
            <p>
              Verified violations may result in suspension, termination and forfeiture of remaining
              credit balance, without refund.
            </p>
          </Prose>
        </PageSection>
      </CarbonPage>
      <SiteFooter />
    </>
  );
}
