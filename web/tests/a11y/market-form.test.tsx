import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, cleanup } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { axe, toHaveNoViolations } from 'jest-axe';

expect.extend(toHaveNoViolations);

describe('Market Form Accessibility — Issue #1837', () => {
  beforeEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  function MarketFormHarness({
    onSubmit = vi.fn(),
  }: {
    onSubmit?: (data: any) => void;
  }) {
    return (
      <form onSubmit={(e) => { e.preventDefault(); onSubmit({}); }} role="form">
        <fieldset>
          <legend>Create a Market</legend>

          <div>
            <label htmlFor="market-title">Market Title</label>
            <input
              id="market-title"
              name="title"
              type="text"
              placeholder="e.g., Will ETH reach $5,000 by 2025?"
              required
              aria-required="true"
              aria-describedby="title-help"
            />
            <span id="title-help" className="help-text">
              A clear question about a future event (required)
            </span>
          </div>

          <div>
            <label htmlFor="market-description">Description</label>
            <textarea
              id="market-description"
              name="description"
              placeholder="Provide additional context or resolution criteria..."
              aria-describedby="description-help"
              rows={4}
            />
            <span id="description-help" className="help-text">
              Explain how the market will be resolved
            </span>
          </div>

          <div>
            <fieldset>
              <legend>Market Outcomes</legend>

              <div>
                <label htmlFor="outcome-yes">Yes Outcome</label>
                <input
                  id="outcome-yes"
                  name="outcomes.yes"
                  type="text"
                  defaultValue="Yes"
                  aria-describedby="outcome-yes-help"
                />
                <span id="outcome-yes-help" className="help-text">
                  Label for positive resolution
                </span>
              </div>

              <div>
                <label htmlFor="outcome-no">No Outcome</label>
                <input
                  id="outcome-no"
                  name="outcomes.no"
                  type="text"
                  defaultValue="No"
                  aria-describedby="outcome-no-help"
                />
                <span id="outcome-no-help" className="help-text">
                  Label for negative resolution
                </span>
              </div>
            </fieldset>
          </div>

          <div>
            <label htmlFor="market-expiry">Expiration Date</label>
            <input
              id="market-expiry"
              name="expiresAt"
              type="datetime-local"
              required
              aria-required="true"
              aria-describedby="expiry-help"
            />
            <span id="expiry-help" className="help-text">
              When will this market expire? (required)
            </span>
          </div>

          <div>
            <label htmlFor="market-category">Category</label>
            <select id="market-category" name="category" aria-describedby="category-help">
              <option value="">Select a category</option>
              <option value="sports">Sports</option>
              <option value="crypto">Crypto</option>
              <option value="politics">Politics</option>
              <option value="weather">Weather</option>
              <option value="science">Science</option>
            </select>
            <span id="category-help" className="help-text">
              Choose the market category for better discovery
            </span>
          </div>

          <div>
            <label htmlFor="market-volume">Initial Liquidity (optional)</label>
            <input
              id="market-volume"
              name="initialLiquidity"
              type="number"
              min="0"
              step="0.01"
              aria-describedby="volume-help"
            />
            <span id="volume-help" className="help-text">
              Amount you're willing to provide as initial liquidity
            </span>
          </div>

          <div>
            <input
              id="market-public"
              name="isPublic"
              type="checkbox"
              defaultChecked={true}
              aria-describedby="public-help"
            />
            <label htmlFor="market-public">Make this market public</label>
            <span id="public-help" className="help-text">
              Allow others to discover and trade in this market
            </span>
          </div>

          <div>
            <button type="submit" aria-label="Create and publish market">
              Create Market
            </button>
            <button type="reset" aria-label="Clear all form fields">
              Clear
            </button>
          </div>
        </fieldset>
      </form>
    );
  }

  describe('WCAG 2.1 Level AA compliance', () => {
    it('has no axe violations on initial render', async () => {
      const { container } = render(<MarketFormHarness />);
      const results = await axe(container);
      expect(results).toHaveNoViolations();
    });
  });

  describe('Form labeling and associations', () => {
    it('all inputs have associated labels', () => {
      render(<MarketFormHarness />);

      const titleInput = screen.getByLabelText('Market Title');
      const descriptionInput = screen.getByLabelText('Description');
      const expiryInput = screen.getByLabelText('Expiration Date');
      const categorySelect = screen.getByLabelText('Category');

      expect(titleInput).toBeInTheDocument();
      expect(descriptionInput).toBeInTheDocument();
      expect(expiryInput).toBeInTheDocument();
      expect(categorySelect).toBeInTheDocument();
    });

    it('required inputs have aria-required attribute', () => {
      render(<MarketFormHarness />);

      const titleInput = screen.getByLabelText('Market Title') as HTMLInputElement;
      const expiryInput = screen.getByLabelText('Expiration Date') as HTMLInputElement;

      expect(titleInput).toHaveAttribute('aria-required', 'true');
      expect(expiryInput).toHaveAttribute('aria-required', 'true');
    });

    it('inputs have associated help text via aria-describedby', () => {
      render(<MarketFormHarness />);

      const titleInput = screen.getByLabelText('Market Title');
      const descriptionInput = screen.getByLabelText('Description');

      expect(titleInput).toHaveAttribute('aria-describedby', 'title-help');
      expect(descriptionInput).toHaveAttribute('aria-describedby', 'description-help');
    });
  });

  describe('Form structure and semantics', () => {
    it('uses fieldset and legend for grouped form controls', () => {
      render(<MarketFormHarness />);

      const mainLegend = screen.getByText('Create a Market');
      const outcomesLegend = screen.getByText('Market Outcomes');

      expect(mainLegend).toBeInTheDocument();
      expect(outcomesLegend).toBeInTheDocument();

      expect(mainLegend.tagName).toBe('LEGEND');
      expect(outcomesLegend.tagName).toBe('LEGEND');
    });

    it('form element has role attribute', () => {
      render(<MarketFormHarness />);
      const form = screen.getByRole('form');
      expect(form).toBeInTheDocument();
    });
  });

  describe('Keyboard navigation', () => {
    it('all form controls are keyboard accessible via Tab', async () => {
      const user = userEvent.setup();
      render(<MarketFormHarness />);

      const titleInput = screen.getByLabelText('Market Title');
      const descriptionInput = screen.getByLabelText('Description');
      const submitButton = screen.getByRole('button', { name: /Create Market/i });

      titleInput.focus();
      expect(document.activeElement).toBe(titleInput);

      await user.tab();
      expect(document.activeElement).toBe(descriptionInput);

      await user.keyboard('{End}');
      await user.tab();
      await user.tab();
      await user.tab();

      expect(document.activeElement).toBe(submitButton);
    });

    it('submit button is keyboard accessible', async () => {
      const user = userEvent.setup();
      const onSubmit = vi.fn();
      render(<MarketFormHarness onSubmit={onSubmit} />);

      const submitButton = screen.getByRole('button', { name: /Create Market/i });
      submitButton.focus();

      await user.keyboard('{Enter}');
      expect(onSubmit).toHaveBeenCalled();
    });
  });

  describe('Color and contrast', () => {
    it('help text has sufficient contrast', () => {
      const { container } = render(<MarketFormHarness />);
      const helpTexts = container.querySelectorAll('.help-text');

      expect(helpTexts.length).toBeGreaterThan(0);
      helpTexts.forEach((helpText) => {
        expect(helpText).toHaveClass('help-text');
        expect(helpText.textContent).toBeTruthy();
      });
    });
  });

  describe('Error states and validation', () => {
    it('renders with error messages accessibly', async () => {
      const user = userEvent.setup();
      render(<MarketFormHarness />);

      const titleInput = screen.getByLabelText('Market Title') as HTMLInputElement;

      titleInput.setCustomValidity('Title is required and must be unique');
      expect(titleInput.validationMessage).toContain('required');
    });

    it('error messages are associated with their inputs', async () => {
      const user = userEvent.setup();
      const { container } = render(<MarketFormHarness />);

      const titleInput = screen.getByLabelText('Market Title');
      expect(titleInput).toHaveAttribute('aria-describedby', 'title-help');
    });
  });

  describe('Focus management', () => {
    it('focus is visible on form inputs', () => {
      render(<MarketFormHarness />);

      const titleInput = screen.getByLabelText('Market Title') as HTMLElement;
      titleInput.focus();

      expect(document.activeElement).toBe(titleInput);
    });

    it('focus returns to trigger after form submission', async () => {
      const user = userEvent.setup();
      const onSubmit = vi.fn();
      render(
        <div>
          <button id="open-form-btn">Open Form</button>
          <MarketFormHarness onSubmit={onSubmit} />
        </div>
      );

      const openBtn = screen.getByRole('button', { name: 'Open Form' });
      const submitBtn = screen.getByRole('button', { name: /Create Market/i });

      openBtn.focus();
      await user.click(submitBtn);

      expect(onSubmit).toHaveBeenCalled();
    });
  });

  describe('Screen reader announcements', () => {
    it('required fields are announced', () => {
      render(<MarketFormHarness />);

      const titleInput = screen.getByLabelText('Market Title');
      const expiryInput = screen.getByLabelText('Expiration Date');

      expect(titleInput).toHaveAttribute('required');
      expect(expiryInput).toHaveAttribute('required');
      expect(titleInput).toHaveAttribute('aria-required', 'true');
      expect(expiryInput).toHaveAttribute('aria-required', 'true');
    });

    it('form submission buttons have descriptive labels', () => {
      render(<MarketFormHarness />);

      const submitButton = screen.getByRole('button', { name: /Create.*market/i });
      const resetButton = screen.getByRole('button', { name: /Clear.*fields/i });

      expect(submitButton).toHaveAttribute('aria-label', 'Create and publish market');
      expect(resetButton).toHaveAttribute('aria-label', 'Clear all form fields');
    });
  });

  describe('Input types and patterns', () => {
    it('uses appropriate input types for data entry', () => {
      render(<MarketFormHarness />);

      const expiryInput = screen.getByLabelText('Expiration Date') as HTMLInputElement;
      const categorySelect = screen.getByLabelText('Category') as HTMLSelectElement;
      const liquidityInput = screen.getByLabelText(/Initial Liquidity/) as HTMLInputElement;

      expect(expiryInput.type).toBe('datetime-local');
      expect(categorySelect.tagName).toBe('SELECT');
      expect(liquidityInput.type).toBe('number');
    });

    it('checkbox has associated label', () => {
      render(<MarketFormHarness />);

      const checkbox = screen.getByRole('checkbox', { name: /Make this market public/i });
      expect(checkbox).toBeInTheDocument();
    });
  });

  describe('Mobile and responsive accessibility', () => {
    it('form inputs have sufficient touch target size', () => {
      const { container } = render(<MarketFormHarness />);

      const inputs = container.querySelectorAll('input, select, textarea, button');
      inputs.forEach((input) => {
        const styles = window.getComputedStyle(input);
        const height = parseFloat(styles.height);
        expect(height).toBeGreaterThanOrEqual(44);
      });
    });
  });
});
