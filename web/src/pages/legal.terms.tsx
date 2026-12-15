import { Tile } from "@/components/ui/carbon";
import { SiteHeader, SiteFooter } from "@/components/site/SiteChrome";
import { CarbonPage, PageHero, PageSection, Prose } from "@/components/site/Page";
import { publicSeo } from "@/lib/seo";
import { setHead } from "@/lib/head";
export default function Terms() {
  setHead(publicSeo({
      title: "Terms of Service — YourTinyServer",
      description: "YourTinyServer Terms of Service, aligned with KmerHosting LLC.",
      path: "/legal/terms",
    }));
  return (
    <>
      <SiteHeader />
      <CarbonPage>
        <PageHero title={<>Terms of Service</>} />
        <PageSection narrow>
          <Prose>
            <p class="kh-prose__meta">Last updated: July 2026</p>

            <Tile class="kh-note">
              <p>
                YourTinyServer is a product of <strong>KmerHosting LLC</strong>. These Terms are
                aligned with, and incorporate by reference, the Terms of Service published at{" "}
                <a
                  href="https://kmerhosting.com/legal/terms"
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  kmerhosting.com/legal/terms
                </a>
                . Where a conflict exists, the KmerHosting Terms prevail.
              </p>
            </Tile>

            <h2>1. Service</h2>
            <p>
              YourTinyServer provides LXC-based Linux server instances. The Service does
              <strong> not</strong> include domain name registration, SSL certificate issuance,
              professional email hosting, or website builder tools. Those products may be purchased
              separately from KmerHosting or any third-party registrar.
            </p>

            <h2>2. Account</h2>
            <p>
              You are responsible for keeping your credentials secure and for all activity carried
              out under your account.
            </p>

            <h2>3. Billing and credits</h2>
            <p>
              Servers are billed against your prepaid account credit balance. Contact support to add
              credit before placing an order or renewal. Unused credit is non-refundable except
              where required by applicable law.
            </p>

            <h2>4. Acceptable use</h2>
            <p>
              You must comply with the Acceptable Use Policy. See our{" "}
              <a href="/legal/abuse">Abuse policy</a>.
            </p>

            <h2>5. Termination</h2>
            <p>
              We may suspend or terminate service for non-payment or AUP violations. You may cancel
              any server at any time from your dashboard.
            </p>

            <h2>6. Liability</h2>
            <p>
              The Service is provided "as is". KmerHosting LLC's liability is limited as described
              in the KmerHosting Terms of Service.
            </p>

            <h2>7. Notices</h2>
            <p>
              No affiliation notice: YourTinyServer is not affiliated with, endorsed by, or
              sponsored by Canonical Ltd. The interface uses Canonical's Vanilla Framework under its
              open source license.
            </p>
          </Prose>
        </PageSection>
      </CarbonPage>
      <SiteFooter />
    </>
  );
}
